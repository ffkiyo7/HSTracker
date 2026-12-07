//! 数字解析：逐字照抄 Swift `Int(String)` 的语义（可选正负号 + 至少一位 ASCII 数字，整串匹配，
//! 不越 64 位）。

/// Swift `Int(s)`。
pub(crate) fn swift_int(s: &str) -> Option<i64> {
    swift_int_bytes(s.as_bytes())
}

/// Swift `Int(s)`，作用于字节（非 ASCII 字节一律不是数字）。
pub(crate) fn swift_int_bytes(b: &[u8]) -> Option<i64> {
    let (neg, digits) = match b.first() {
        Some(b'-') => (true, &b[1..]),
        Some(b'+') => (false, &b[1..]),
        _ => (false, b),
    };
    if digits.is_empty() {
        return None;
    }
    let mut v: i64 = 0;
    for &d in digits {
        if !d.is_ascii_digit() {
            return None;
        }
        let d = i64::from(d - b'0');
        v = if neg {
            v.checked_mul(10)?.checked_sub(d)?
        } else {
            v.checked_mul(10)?.checked_add(d)?
        };
    }
    Some(v)
}

/// 纯 ASCII 十进制无符号数（日志里的 id、计数等），不接受符号。
pub(crate) fn uint(s: &str) -> Option<u32> {
    let b = s.as_bytes();
    if b.is_empty() || b.len() > 10 {
        return None;
    }
    let mut v: u64 = 0;
    for &d in b {
        if !d.is_ascii_digit() {
            return None;
        }
        v = v * 10 + u64::from(d - b'0');
    }
    u32::try_from(v).ok()
}

/// 带符号的 32 位整数（`EffectIndex=-1`、`SubOption=-1` 等）。
pub(crate) fn int32(s: &str) -> Option<i32> {
    swift_int(s).and_then(|v| i32::try_from(v).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swift_int_semantics() {
        assert_eq!(swift_int("0572520"), Some(572_520));
        assert_eq!(swift_int("+5"), Some(5));
        assert_eq!(swift_int("-5"), Some(-5));
        assert_eq!(swift_int("-"), None);
        assert_eq!(swift_int(""), None);
        assert_eq!(swift_int("5 "), None);
        assert_eq!(swift_int("9223372036854775807"), Some(i64::MAX));
        assert_eq!(swift_int("-9223372036854775808"), Some(i64::MIN));
        assert_eq!(swift_int("9223372036854775808"), None);
        assert_eq!(uint("42"), Some(42));
        assert_eq!(uint("+42"), None);
        assert_eq!(uint("4294967296"), None);
        assert_eq!(int32("-1"), Some(-1));
    }
}

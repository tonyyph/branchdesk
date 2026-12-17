//! RFC 3339 timestamps as instants. Pure, no dependencies.
//!
//! Event times are strings in the contract. Ordering them as strings is only
//! right for one clock in UTC (`…Z`); a run that mixes `Z` and `+07:00`
//! offsets (two devices, or a backend in local time) must be compared as
//! instants.

/// Nanoseconds since 1970-01-01T00:00:00Z, or `None` when `s` is not
/// `YYYY-MM-DDTHH:MM:SS[.fraction](Z|±HH:MM)`. Fractions beyond 9 digits are
/// cut (not rounded). Leap seconds (`:60`) are refused.
pub fn parse_rfc3339_nanos(s: &str) -> Option<i128> {
    let b = s.as_bytes();
    if b.len() < 20 {
        return None;
    }
    let num = |r: std::ops::Range<usize>| -> Option<i64> {
        let part = b.get(r)?;
        if part.is_empty() || !part.iter().all(u8::is_ascii_digit) {
            return None;
        }
        Some(part.iter().fold(0i64, |n, d| n * 10 + i64::from(d - b'0')))
    };
    if b[4] != b'-'
        || b[7] != b'-'
        || !matches!(b[10], b'T' | b't' | b' ')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let (year, month, day) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hour, min, sec) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&month)
        || day < 1
        || day > days_in_month(year, month)
        || hour > 23
        || min > 59
        || sec > 59
    {
        return None;
    }
    let mut i = 19;
    let mut nanos: i64 = 0;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            if i - start < 9 {
                nanos = nanos * 10 + i64::from(b[i] - b'0');
            }
            i += 1;
        }
        let digits = i - start;
        if digits == 0 {
            return None;
        }
        for _ in digits..9 {
            nanos *= 10;
        }
    }
    let offset_secs: i64 = match b.get(i) {
        Some(b'Z' | b'z') if i + 1 == b.len() => 0,
        Some(&sign @ (b'+' | b'-')) if i + 6 == b.len() && b[i + 3] == b':' => {
            let (oh, om) = (num(i + 1..i + 3)?, num(i + 4..i + 6)?);
            if oh > 23 || om > 59 {
                return None;
            }
            let o = oh * 3600 + om * 60;
            if sign == b'+' { o } else { -o }
        }
        _ => return None,
    };
    let days = days_from_civil(year, month, day);
    let secs = days * 86_400 + hour * 3600 + min * 60 + sec - offset_secs;
    Some(i128::from(secs) * 1_000_000_000 + i128::from(nanos))
}

fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if is_leap(y) => 29,
        _ => 28,
    }
}

/// Days since 1970-01-01 (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::parse_rfc3339_nanos as p;

    #[test]
    fn epoch_and_known_instants() {
        assert_eq!(p("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(p("2000-03-01T00:00:00Z"), Some(951_868_800 * 1_000_000_000));
        assert_eq!(
            p("2026-12-08T09:12:03.096Z"),
            Some(1_796_721_123_096_000_000)
        );
        assert_eq!(p("1969-12-31T23:59:59.5Z"), Some(-500_000_000));
    }

    #[test]
    fn offsets_name_the_same_instant() {
        let z = p("2026-12-08T02:12:03.100Z").unwrap();
        assert_eq!(p("2026-12-08T09:12:03.100+07:00"), Some(z));
        assert_eq!(p("2026-12-07T21:12:03.100-05:00"), Some(z));
        assert_eq!(p("2026-12-08T02:12:03.1+00:00"), Some(z));
        // string order would put "09:12" after "21:12" of the day before, and both after "02:12Z"
        assert!(p("2026-12-08T08:00:00+07:00").unwrap() < p("2026-12-08T02:00:00Z").unwrap());
    }

    #[test]
    fn fractions_up_to_nanoseconds() {
        assert_eq!(p("1970-01-01T00:00:00.000000001Z"), Some(1));
        assert_eq!(p("1970-01-01T00:00:00.1234567899Z"), Some(123_456_789));
    }

    #[test]
    fn refuses_what_is_not_an_instant() {
        for bad in [
            "",
            "2026-12-08",
            "2026-12-08T09:12:03",
            "2026-12-08T09:12:03.Z",
            "2026-13-08T09:12:03Z",
            "2026-02-29T09:12:03Z",
            "2026-12-08T24:00:00Z",
            "2026-12-08T09:12:60Z",
            "2026-12-08T09:12:03+0700",
            "2026-12-08T09:12:03+07:00x",
            "2026-12-08T09:12:03Q",
        ] {
            assert_eq!(p(bad), None, "{bad}");
        }
        assert!(p("2024-02-29T00:00:00Z").is_some());
    }
}

use jiff::{ToSpan, civil::DateTime};

/// Normalizes a source's added date to UTC `YYYY-MM-DDTHH:MM:SSZ`.
/// Accepts a date, a date and time (read as UTC, as Zotero writes it), and a
/// date and time with `Z` or a numeric offset such as BibDesk's `+0000` or
/// `-05:00`. Anything else, including impossible dates, returns `None`.
pub fn added_date(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let (local, offset) = match raw.len() {
        10 | 19 => (raw, 0),
        _ => (raw.get(..19)?, offset_minutes(raw.get(19..)?.trim_start())?),
    };
    let value = local.replace(' ', "T");
    let value = if value.len() == 10 {
        format!("{value}T00:00:00")
    } else {
        value
    };
    let b = value.as_bytes();
    if b.len() != 19 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    if b.iter()
        .enumerate()
        .any(|(index, byte)| !matches!(index, 4 | 7 | 10 | 13 | 16) && !byte.is_ascii_digit())
    {
        return None;
    }
    let number = |start: usize, end: usize| value.get(start..end)?.parse::<i64>().ok();
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    let part = |number: i64| i8::try_from(number).ok();
    let utc = DateTime::new(
        i16::try_from(year).ok()?,
        part(month)?,
        part(day)?,
        part(hour)?,
        part(minute)?,
        part(second)?,
        0,
    )
    .ok()?
    .checked_sub(offset.minutes())
    .ok()?;
    (year > 0 && (1..=9999).contains(&utc.year())).then(|| format!("{utc}Z"))
}

/// A Unix time in milliseconds as UTC `YYYY-MM-DDTHH:MMZ`.
pub fn utc_minute(unix_ms: u64) -> String {
    i64::try_from(unix_ms)
        .ok()
        .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
        .unwrap_or(jiff::Timestamp::MAX)
        .strftime("%Y-%m-%dT%H:%MZ")
        .to_string()
}

/// `Z`, `+HHMM`, `+HH:MM` or the same with `-`, as minutes east of UTC.
fn offset_minutes(tail: &str) -> Option<i64> {
    if tail == "Z" {
        return Some(0);
    }
    let sign = match tail.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let (hours, minutes) = match tail.get(1..)? {
        digits if digits.len() == 4 => (digits.get(..2)?, digits.get(2..)?),
        digits if digits.len() == 5 && digits.as_bytes()[2] == b':' => (digits.get(..2)?, digits.get(3..)?),
        _ => return None,
    };
    if !(hours.bytes().chain(minutes.bytes())).all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let (hours, minutes) = (hours.parse::<i64>().ok()?, minutes.parse::<i64>().ok()?);
    (hours <= 14 && minutes <= 59).then_some(sign * (hours * 60 + minutes))
}

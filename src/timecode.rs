use crate::Result;

/// Parse a timestamp into seconds.
///
/// Compact digit forms:
///   1-3 digits  -> seconds.hundredths      "036"   = 0.36 s
///   4 digits    -> MMSS                    "1036"  = 10:36
///   5-6 digits  -> HMMSS / HHMMSS          "12345" = 1:23:45
/// Explicit forms: "1:23.5", "10:36", "12.5"
pub fn parse(input: &str) -> Result<f64> {
    let s = input.trim();
    if s.is_empty() {
        return Err("empty timestamp".into());
    }
    if s.contains(':') {
        return parse_clock(s);
    }
    if s.contains('.') {
        return parse_seconds(s);
    }
    parse_digits(s)
}

fn parse_digits(s: &str) -> Result<f64> {
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("'{s}' is not a valid timestamp").into());
    }
    if s.len() <= 3 {
        let n: u64 = s.parse()?;
        return Ok(n as f64 / 100.0);
    }
    if s.len() > 6 {
        return Err(format!("'{s}' is too long (max 6 digits, HHMMSS)").into());
    }

    let (rest, ss) = s.split_at(s.len() - 2);
    let (hh, mm) = if rest.len() > 2 {
        rest.split_at(rest.len() - 2)
    } else {
        ("0", rest)
    };

    let ss: u64 = ss.parse()?;
    let mm: u64 = mm.parse()?;
    let hh: u64 = hh.parse()?;
    if ss >= 60 || mm >= 60 {
        return Err(format!("'{s}': minutes and seconds must be below 60").into());
    }
    Ok((hh * 3600 + mm * 60 + ss) as f64)
}

fn parse_seconds(s: &str) -> Result<f64> {
    let v: f64 = s.parse().map_err(|_| format!("'{s}' is not a valid timestamp"))?;
    if v < 0.0 {
        return Err("timestamps cannot be negative".into());
    }
    Ok(v)
}

fn parse_clock(s: &str) -> Result<f64> {
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() > 3 {
        return Err(format!("'{s}' has too many ':' parts").into());
    }
    let bad = || format!("'{s}' is not a valid timestamp");

    let secs: f64 = parts[parts.len() - 1].parse().map_err(|_| bad())?;
    let mins: u64 = parts[parts.len() - 2].parse().map_err(|_| bad())?;
    let hours: u64 = if parts.len() == 3 { parts[0].parse().map_err(|_| bad())? } else { 0 };

    if secs < 0.0 || secs >= 60.0 || mins >= 60 {
        return Err(format!("'{s}': minutes and seconds must be below 60").into());
    }
    Ok((hours * 3600 + mins * 60) as f64 + secs)
}

/// Format for ffmpeg (-ss / -t): plain seconds with millisecond precision.
pub fn ffmpeg(secs: f64) -> String {
    format!("{secs:.3}")
}

/// Human friendly: H:MM:SS.cc
pub fn pretty(secs: f64) -> String {
    let total_cs = (secs * 100.0).round() as u64;
    let cs = total_cs % 100;
    let total = total_cs / 100;
    let (h, m, s) = (total / 3600, (total / 60) % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}.{cs:02}")
    } else {
        format!("{m}:{s:02}.{cs:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> f64 {
        parse(s).unwrap()
    }

    #[test]
    fn short_forms_are_hundredths() {
        assert_eq!(p("036"), 0.36);
        assert_eq!(p("047"), 0.47);
        assert_eq!(p("150"), 1.5);
        assert_eq!(p("5"), 0.05);
    }

    #[test]
    fn four_digits_are_mmss() {
        assert_eq!(p("1036"), 636.0);
        assert_eq!(p("1146"), 706.0);
        assert_eq!(p("0105"), 65.0);
    }

    #[test]
    fn five_and_six_digits() {
        assert_eq!(p("12345"), 5025.0);
        assert_eq!(p("011500"), 4500.0);
    }

    #[test]
    fn explicit_forms() {
        assert_eq!(p("10:36"), 636.0);
        assert_eq!(p("1:00:05"), 3605.0);
        assert_eq!(p("12.5"), 12.5);
        assert_eq!(p("1:23.5"), 83.5);
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse("abc").is_err());
        assert!(parse("1075").is_err()); // 75 seconds
        assert!(parse("1234567").is_err());
        assert!(parse("").is_err());
    }
}

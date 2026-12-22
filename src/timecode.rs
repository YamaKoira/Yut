use crate::Result;
use std::fmt;

/// Seconds or minutes of 60 or more in a clock-style timestamp (036 066 ...).
/// Printed as just its message: "microwave", or something sillier for certain seconds.
#[derive(Debug)]
pub struct Microwave(pub &'static str);

impl fmt::Display for Microwave {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for Microwave {}

const SIX_SEVEN: [&str; 5] = ["six seven", "brainrot", "mango mango mango", "skibidi", "lobotomy"];

/// The error for an out-of-range clock value. `secs` is the seconds part as typed.
pub fn microwave(secs: u64) -> Microwave {
    Microwave(match secs {
        69 => "Nice....",
        67 => SIX_SEVEN[pick(SIX_SEVEN.len())],
        _ => "microwave",
    })
}

/// Cheap random pick without a dependency. The clock is mixed with the process id and
/// hashed, because Windows only ticks in 100 ns steps and the raw low digits would be useless.
fn pick(n: usize) -> usize {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let x = (nanos ^ ((std::process::id() as u64) << 32)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    ((x >> 33) as usize) % n
}

/// Parse a timestamp into seconds.
///
/// Compact digit forms read as [H][MM]SS, the leading 0 is just padding:
///   "036"   = 0:36        "236"   = 2:36      "1036"  = 10:36
///   "12345" = 1:23:45     "011500" = 1:15:00
/// An optional fraction may follow:  "036.5" = 36.5 s
/// Explicit forms also work:         "10:36", "1:23.5"
pub fn parse(input: &str) -> Result<f64> {
    let s = input.trim();
    if s.is_empty() {
        return Err("empty timestamp".into());
    }
    if s.contains(':') {
        return parse_clock(s);
    }

    let (int_part, frac_part) = match s.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (s, None),
    };

    let mut secs = parse_compact(int_part, s)?;

    if let Some(f) = frac_part {
        if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!("'{s}' is not a valid timestamp").into());
        }
        secs += format!("0.{f}").parse::<f64>()?;
    }
    Ok(secs)
}

fn parse_compact(s: &str, whole: &str) -> Result<f64> {
    let invalid = || format!("'{whole}' is not a valid timestamp");
    if s.is_empty() || s.len() > 6 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid().into());
    }

    let (rest, ss) = if s.len() <= 2 { ("", s) } else { s.split_at(s.len() - 2) };
    let (hh, mm) = match rest.len() {
        0 => ("", ""),
        1 | 2 => ("", rest),
        _ => rest.split_at(rest.len() - 2),
    };

    let num = |x: &str| -> Result<u64> {
        if x.is_empty() {
            Ok(0)
        } else {
            x.parse().map_err(|_| invalid().into())
        }
    };
    let (ss, mm, hh) = (num(ss)?, num(mm)?, num(hh)?);

    if ss >= 60 {
        return Err(Box::new(microwave(ss)));
    }
    if mm >= 60 {
        return Err(Box::new(microwave(0)));
    }
    Ok((hh * 3600 + mm * 60 + ss) as f64)
}

fn parse_clock(s: &str) -> Result<f64> {
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() > 3 {
        return Err(format!("'{s}' has too many ':' parts").into());
    }
    let bad = || format!("'{s}' is not a valid timestamp");
    // Only digits (no "1:nan", "1:1e3").
    if !s.bytes().all(|b| b.is_ascii_digit() || matches!(b, b':' | b'.')) {
        return Err(bad().into());
    }

    let secs: f64 = parts[parts.len() - 1].parse().map_err(|_| bad())?;
    let mins: u64 = parts[parts.len() - 2].parse().map_err(|_| bad())?;
    let hours: u64 = if parts.len() == 3 { parts[0].parse().map_err(|_| bad())? } else { 0 };

    if secs >= 60.0 {
        return Err(Box::new(microwave(secs.floor() as u64)));
    }
    if secs < 0.0 || mins >= 60 {
        return Err(Box::new(microwave(0)));
    }
    Ok((hours * 3600 + mins * 60) as f64 + secs)
}

/// Format for ffmpeg (-ss / -t): plain seconds with millisecond precision.
pub fn ffmpeg(secs: f64) -> String {
    format!("{secs:.3}")
}

/// Clock style with milliseconds, which `parse` reads back exactly: `0:36.500`,
/// `1:23:45.000` for long videos.
pub fn clock(secs: f64) -> String {
    let total_ms = (secs.max(0.0) * 1000.0).round() as u64;
    let hours = total_ms / 3_600_000;
    let minutes = (total_ms / 60_000) % 60;
    let s = (total_ms % 60_000) as f64 / 1000.0;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{s:06.3}")
    } else {
        format!("{minutes}:{s:06.3}")
    }
}

/// Human friendly: M:SS, H:MM:SS, with hundredths only when present.
pub fn pretty(secs: f64) -> String {
    let total_cs = (secs * 100.0).round() as u64;
    let cs = total_cs % 100;
    let total = total_cs / 100;
    let (h, m, s) = (total / 3600, (total / 60) % 60, total % 60);

    let mut out = if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") };
    if cs != 0 {
        out.push_str(&format!(".{cs:02}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> f64 {
        parse(s).unwrap()
    }

    #[test]
    fn seconds_with_padding() {
        assert_eq!(p("036"), 36.0);
        assert_eq!(p("047"), 47.0);
        assert_eq!(p("36"), 36.0);
        assert_eq!(p("5"), 5.0);
    }

    #[test]
    fn minutes_and_seconds() {
        assert_eq!(p("236"), 156.0);
        assert_eq!(p("1036"), 636.0);
        assert_eq!(p("1146"), 706.0);
        assert_eq!(p("0105"), 65.0);
    }

    #[test]
    fn hours() {
        assert_eq!(p("12345"), 5025.0);
        assert_eq!(p("011500"), 4500.0);
    }

    #[test]
    fn fractions_and_explicit() {
        assert_eq!(p("036.5"), 36.5);
        assert_eq!(p("1036.25"), 636.25);
        assert_eq!(p("10:36"), 636.0);
        assert_eq!(p("1:00:05"), 3605.0);
        assert_eq!(p("1:23.5"), 83.5);
    }

    #[test]
    fn rejects_garbage() {
        for bad in ["abc", "1234567", "", "1.2.3", "12.", "1:nan", "1:1e1", "1:-5", "1:+5", ":", "1:"] {
            let e = parse(bad).unwrap_err();
            assert!(!e.is::<Microwave>(), "{bad} should be a plain error");
        }
    }

    #[test]
    fn sixty_or_more_is_microwave() {
        for bad in ["066", "1075", "75", "1260", "6036", "0:75", "1:60:00"] {
            let e = parse(bad).unwrap_err();
            assert!(e.is::<Microwave>(), "{bad} should be microwave");
            assert_eq!(e.to_string(), "microwave");
        }
    }

    #[test]
    fn sixty_nine_is_nice() {
        for bad in ["069", "1069", "0:69", "0:69.5"] {
            assert_eq!(parse(bad).unwrap_err().to_string(), "Nice....", "{bad}");
        }
    }

    #[test]
    fn sixty_seven_is_one_of_the_list() {
        for bad in ["067", "1067", "0:67", "0:67.5"] {
            let msg = parse(bad).unwrap_err().to_string();
            assert!(SIX_SEVEN.contains(&msg.as_str()), "{bad} gave {msg}");
        }
    }

    #[test]
    fn clock_round_trips() {
        for secs in [0.0, 36.5, 59.999, 636.25, 3605.0, 5025.125] {
            assert_eq!(p(&clock(secs)), secs, "{}", clock(secs));
        }
        assert_eq!(clock(36.5), "0:36.500");
        assert_eq!(clock(3605.0), "1:00:05.000");
    }

    #[test]
    fn pick_stays_in_range() {
        for _ in 0..1000 {
            assert!(pick(5) < 5);
        }
    }
}

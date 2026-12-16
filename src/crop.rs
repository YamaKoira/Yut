//! `c WxH` / `c WxH+X+Y`: crop the video to a rectangle.
use crate::Result;

/// A crop rectangle in video pixels (as the video is shown, after rotation metadata).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crop {
    pub w: u32,
    pub h: u32,
    /// Top-left corner. None = centred.
    pub pos: Option<(u32, u32)>,
}

impl Crop {
    /// Parse `470x450` (centred) or `470x450+120+40` (120 px from the left, 40 from the top).
    pub fn parse(raw: &str) -> Result<Crop> {
        let bad = || -> Box<dyn std::error::Error> {
            format!("crop size '{raw}' should look like 470x450 or 470x450+120+40").into()
        };
        let lower = raw.to_lowercase();
        let mut parts = lower.split('+');
        let size = parts.next().ok_or_else(bad)?;
        let (w, h) = size.split_once('x').ok_or_else(bad)?;
        let w: u32 = w.trim().parse().map_err(|_| bad())?;
        let h: u32 = h.trim().parse().map_err(|_| bad())?;
        if w < 2 || h < 2 {
            return Err(format!("crop size {w}x{h} is too small (at least 2x2)").into());
        }
        let pos = match (parts.next(), parts.next(), parts.next()) {
            (None, None, None) => None,
            (Some(x), Some(y), None) => {
                let x: u32 = x.trim().parse().map_err(|_| bad())?;
                let y: u32 = y.trim().parse().map_err(|_| bad())?;
                Some((x, y))
            }
            _ => return Err(bad()),
        };
        Ok(Crop { w, h, pos })
    }

    /// Odd sizes are rounded down to even (yuv420p needs even dimensions).
    pub fn is_odd(&self) -> bool {
        self.w % 2 == 1 || self.h % 2 == 1
    }

    /// ffmpeg crop filter. Clamped so a box that runs past the edge just stops at the edge,
    /// and rounded down to even sizes.
    pub fn filter(&self) -> String {
        let w = format!("trunc(min({},iw)/2)*2", self.w);
        let h = format!("trunc(min({},ih)/2)*2", self.h);
        match self.pos {
            None => format!("crop=w='{w}':h='{h}'"),
            Some((x, y)) => format!("crop=w='{w}':h='{h}':x='min({x},iw-ow)':y='min({y},ih-oh)'"),
        }
    }

    /// As typed on the command line: `470x450` or `470x450+120+40`.
    pub fn arg(&self) -> String {
        match self.pos {
            None => format!("{}x{}", self.w, self.h),
            Some((x, y)) => format!("{}x{}+{x}+{y}", self.w, self.h),
        }
    }

    pub fn describe(&self) -> String {
        match self.pos {
            None => format!("{}x{} (centred)", self.w, self.h),
            Some((x, y)) => format!("{}x{} at {x},{y}", self.w, self.h),
        }
    }
}

/// The -vf chain: optional crop, then the usual even-size safety scale (or another final filter).
pub fn chain(crop: Option<&Crop>, last: &str) -> String {
    match crop {
        Some(c) => format!("{},{last}", c.filter()),
        None => last.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_centred_and_positioned() {
        assert_eq!(Crop::parse("470x450").unwrap(), Crop { w: 470, h: 450, pos: None });
        assert_eq!(Crop::parse("470X450+120+40").unwrap(), Crop { w: 470, h: 450, pos: Some((120, 40)) });
        assert_eq!(Crop::parse("2x2+0+0").unwrap().pos, Some((0, 0)));
    }

    #[test]
    fn rejects_junk() {
        for bad in ["470", "470x", "x450", "470x450+1", "470x450+1+2+3", "0x10", "-4x10", "axb"] {
            assert!(Crop::parse(bad).is_err(), "{bad} should fail");
        }
    }

    #[test]
    fn filter_text() {
        let c = Crop::parse("471x450+3+4").unwrap();
        assert!(c.is_odd());
        assert_eq!(
            c.filter(),
            "crop=w='trunc(min(471,iw)/2)*2':h='trunc(min(450,ih)/2)*2':x='min(3,iw-ow)':y='min(4,ih-oh)'"
        );
    }
}

pub enum ColorSpec {
    Hsv(u16, u8),
    Temp(u16),
}

pub fn hex_to_hsv(hex: &str) -> Option<(u16, u8)> {
    let digits = hex.strip_prefix('#')?;
    if digits.len() != 6 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&digits[0..2], 16).ok()? as f64 / 255.0;
    let g = u8::from_str_radix(&digits[2..4], 16).ok()? as f64 / 255.0;
    let b = u8::from_str_radix(&digits[4..6], 16).ok()? as f64 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let hue = if delta == 0.0 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / delta) % 6.0)
    } else if max == g {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    let hue = if hue < 0.0 { hue + 360.0 } else { hue };
    let sat = if max == 0.0 { 0.0 } else { delta / max };
    Some(((hue.round() as u16) % 360, (sat * 100.0).round() as u8))
}

pub fn hsv_to_hex(hue: u16, sat: u8) -> String {
    let h = (hue % 360) as f64;
    let s = (sat.min(100)) as f64 / 100.0;
    let c = s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = 1.0 - c;
    let (r, g, b) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    format!(
        "#{:02x}{:02x}{:02x}",
        ((r + m) * 255.0).round() as u8,
        ((g + m) * 255.0).round() as u8,
        ((b + m) * 255.0).round() as u8
    )
}

pub fn parse_color(word: &str) -> Result<ColorSpec, String> {
    let w = word.trim().to_ascii_lowercase();
    if let Some(hex) = w.strip_prefix('#') {
        if let Some((h, s)) = hex_to_hsv(&format!("#{hex}")) {
            return Ok(ColorSpec::Hsv(h, s));
        }
        return Err(format!("{word:?} is not a #rrggbb colour"));
    }
    let named: Option<(&str, u16, u8)> = match w.as_str() {
        "red" => Some(("red", 0, 100)),
        "orange" => Some(("orange", 30, 100)),
        "yellow" => Some(("yellow", 60, 100)),
        "green" => Some(("green", 120, 100)),
        "cyan" => Some(("cyan", 180, 100)),
        "blue" => Some(("blue", 240, 100)),
        "purple" => Some(("purple", 270, 100)),
        "pink" => Some(("pink", 330, 100)),
        _ => None,
    };
    if let Some((_, h, s)) = named {
        return Ok(ColorSpec::Hsv(h, s));
    }
    match w.as_str() {
        "warm" => Ok(ColorSpec::Temp(2700)),
        "white" => Ok(ColorSpec::Temp(6500)),
        _ => Err(format!(
            "{word:?} is not a colour I know (try #rrggbb, red, green, blue, warm, white)"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrip() {
        for (hex, h, s) in [
            ("#ff0000", 0u16, 100u8),
            ("#00ff00", 120, 100),
            ("#0000ff", 240, 100),
            ("#ff8800", 32, 100),
        ] {
            let (hh, ss) = hex_to_hsv(hex).unwrap();
            assert!((hh as i32 - h as i32).abs() <= 2, "{hex}: hue {hh} != {h}");
            assert_eq!(ss, s, "{hex}: sat {ss} != {s}");
        }
    }

    #[test]
    fn hsv_hex_roundtrip() {
        let hex = hsv_to_hex(195, 100);
        let (h, s) = hex_to_hsv(&hex).unwrap();
        assert!((h as i32 - 195).abs() <= 1);
        assert!(s >= 99);
    }
}

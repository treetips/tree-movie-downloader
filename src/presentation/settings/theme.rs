//! 設定画面で使う色の変換。

use gpui_kit::Hsla;

pub fn parse_hex(text: &str) -> Option<Hsla> {
    gpui_kit::Rgba::try_from(text.trim()).ok().map(Hsla::from)
}

pub fn hex_string(color: Hsla) -> String {
    let rgba = color.to_rgb();
    format!(
        "#{:02X}{:02X}{:02X}",
        (rgba.r * 255.0).round().clamp(0.0, 255.0) as u8,
        (rgba.g * 255.0).round().clamp(0.0, 255.0) as u8,
        (rgba.b * 255.0).round().clamp(0.0, 255.0) as u8
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colors_round_trip() {
        for hex in ["#000000", "#FFFFFF", "#1E1E1E", "#F0F4F8"] {
            let color = parse_hex(hex).expect("valid hex");
            assert_eq!(hex_string(color), hex);
        }
        assert!(parse_hex("not-a-color").is_none());
    }
}

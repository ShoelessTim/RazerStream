//! The look of each ship maker's cockpit: colours from the game's HUD styles
//! as collected by the StarMFD and StarScreen projects (both MIT), a frame
//! shape and a typeface feel. No game artwork, logos or fonts are used.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame {
    Square,
    /// Corners cut at top-left and bottom-right.
    Chamfer(i32),
    /// Corners cut at top-right and bottom-left.
    ChamferOther(i32),
    AllCorners(i32),
    Rounded(u32),
    Rivets,
    StripeBottom,
    StripeTop,
    Hairline,
    Brackets,
    Notches,
    Slant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub name: &'static str,
    pub frame_color: [u8; 3],
    pub value: [u8; 3],
    pub gauge: [u8; 3],
    pub back: [u8; 3],
    pub frame: Frame,
    /// Typefaces to try, best first: Windows names, then macOS ones.
    pub fonts: &'static [&'static str],
}

const fn rgb(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

const DIN: &[&str] = &["bahnschrift.ttf", "DIN Condensed Bold.ttf", "DIN Alternate Bold.ttf"];
const NARROW: &[&str] = &["ARIALNB.TTF", "arialnb.ttf", "Arial Narrow Bold.ttf", "framd.ttf"];
const IMPACT: &[&str] = &["impact.ttf", "Impact.ttf"];
const GEOMETRIC: &[&str] = &["Futura.ttc", "century.ttf", "segoeuib.ttf"];
const HUMANIST: &[&str] = &["seguisb.ttf", "Avenir Next.ttc", "Avenir.ttc"];
const GROTESK: &[&str] = &["arialbd.ttf", "Arial Bold.ttf", "Helvetica.ttc"];

macro_rules! look {
    ($name:expr, $frame:expr, $value:expr, $gauge:expr, $back:expr, $shape:expr, $fonts:expr) => {
        Look {
            name: $name,
            frame_color: rgb($frame),
            value: rgb($value),
            gauge: rgb($gauge),
            back: rgb($back),
            frame: $shape,
            fonts: $fonts,
        }
    };
}

pub const NEUTRAL: Look = look!("Neutral", 0x5FD4E6, 0xD8F6FA, 0x5FD4E6, 0x05090C, Frame::Square, GROTESK);

/// Class name prefix, maker name, look.
pub const MAKERS: [(&str, &str, Look); 12] = [
    ("AEGS", "Aegis", look!("Aegis", 0x6CB8C7, 0x63F6FF, 0x63F6FF, 0x0B1518, Frame::Chamfer(13), DIN)),
    ("ANVL", "Anvil", look!("Anvil", 0x36FFD0, 0x36FFD0, 0x5CA9DE, 0x08111C, Frame::Rivets, IMPACT)),
    ("DRAK", "Drake", look!("Drake", 0xFF9E39, 0xFFFFE0, 0xFF9E39, 0x261B0A, Frame::StripeBottom, NARROW)),
    ("ORIG", "Origin", look!("Origin", 0x77A9F4, 0xFFFEFD, 0x77A9F4, 0x172232, Frame::Hairline, GEOMETRIC)),
    ("CRUS", "Crusader", look!("Crusader", 0x0084DD, 0x0BE3F9, 0x0BE3F9, 0x04072E, Frame::Rounded(16), HUMANIST)),
    ("RSI", "Roberts Space", look!("RSI", 0x918DD1, 0xFFFEFD, 0xF19220, 0x0E1213, Frame::Brackets, DIN)),
    ("MISC", "Musashi", look!("MISC", 0xC2A957, 0x00D7C8, 0x00D7C8, 0x1B1A17, Frame::Notches, GROTESK)),
    ("ARGO", "Argo", look!("Argo", 0xF16604, 0xC0DEC2, 0xF16604, 0x181B1B, Frame::StripeTop, DIN)),
    ("MRAI", "Mirai", look!("Mirai", 0x4488EA, 0x20EDF8, 0x20EDF8, 0x0E0E2E, Frame::Slant, NARROW)),
    ("ESPR", "Esperia", look!("Esperia", 0xB28CFF, 0xF0EEFA, 0x7A8CF2, 0x0E1018, Frame::ChamferOther(18), DIN)),
    ("KRIG", "Kruger", look!("Kruger", 0x48E4AC, 0xDDDBB7, 0x48E4AC, 0x161F19, Frame::AllCorners(9), GROTESK)),
    ("GAMA", "Gatac", look!("Gatac", 0xA56DFD, 0x71DEF7, 0x71DEF7, 0x110D24, Frame::Rounded(16), HUMANIST)),
];

/// The class name prefix is exact; the maker name is the fallback.
pub fn for_ship(class_name: &str, manufacturer: &str) -> Look {
    let prefix = class_name.split('_').next().unwrap_or("");
    MAKERS
        .iter()
        .find(|(p, _, _)| p.eq_ignore_ascii_case(prefix))
        .or_else(|| MAKERS.iter().find(|(_, m, _)| manufacturer.contains(m)))
        .map_or(NEUTRAL, |(_, _, look)| *look)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_maker() {
        assert_eq!(for_ship("DRAK_Cutter", "").name, "Drake");
        assert_eq!(for_ship("RSI_Aurora_MR", "Roberts Space Industries").name, "RSI");
        assert_eq!(for_ship("XXXX_Thing", "Roberts Space Industries").name, "RSI");
        assert_eq!(for_ship("CNOU_Mustang", "Consolidated Outland").name, "Neutral");
    }
}

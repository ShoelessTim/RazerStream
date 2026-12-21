//! Key names used in layout files, and the codes sent for them. Games read
//! scan codes, so every game key is sent as one; media keys use virtual keys.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    Scan { code: u16, extended: bool },
    Virtual(u16),
}

/// Modifiers first, then the key; pressed in order, released in reverse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stroke(pub Vec<Code>);

const fn scan(code: u16) -> Code {
    Code::Scan { code, extended: false }
}

fn code(name: &str) -> Option<Code> {
    let letters = "QWERTYUIOPASDFGHJKLZXCVBNM";
    // Scan codes of the letters, in the order above (keyboard rows).
    const LETTER_CODES: [u16; 26] = [
        0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1E, 0x1F, 0x20, 0x21, 0x22,
        0x23, 0x24, 0x25, 0x26, 0x2C, 0x2D, 0x2E, 0x2F, 0x30, 0x31, 0x32,
    ];
    if name.len() == 1 {
        let c = name.chars().next()?;
        if let Some(i) = letters.find(c) {
            return Some(scan(LETTER_CODES[i]));
        }
        if let Some(d) = c.to_digit(10) {
            // 1 to 9 are 0x02 to 0x0A; 0 follows them.
            return Some(scan(if d == 0 { 0x0B } else { 0x01 + d as u16 }));
        }
    }
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u16>().ok()) {
        return match n {
            1..=10 => Some(scan(0x3A + n)),
            11 => Some(scan(0x57)),
            12 => Some(scan(0x58)),
            _ => None,
        };
    }
    if let Some(d) = name.strip_prefix("Num").and_then(|n| n.parse::<usize>().ok()) {
        const NUMPAD: [u16; 10] = [0x52, 0x4F, 0x50, 0x51, 0x4B, 0x4C, 0x4D, 0x47, 0x48, 0x49];
        return NUMPAD.get(d).map(|&c| scan(c));
    }
    Some(match name {
        "Escape" => scan(0x01),
        "Tab" => scan(0x0F),
        "Enter" => scan(0x1C),
        "Space" => scan(0x39),
        "Backspace" => scan(0x0E),
        "LAlt" => scan(0x38),
        "RAlt" => Code::Scan { code: 0x38, extended: true },
        "LCtrl" => scan(0x1D),
        "LShift" => scan(0x2A),
        "RShift" => scan(0x36),
        "Decimal" => scan(0x53),
        "Add" => scan(0x4E),
        "Subtract" => scan(0x4A),
        "Multiply" => scan(0x37),
        "Divide" => Code::Scan { code: 0x35, extended: true },
        "Oem1" => scan(0x27),
        "Oem5" => scan(0x2B),
        "Minus" => scan(0x0C),
        "Period" => scan(0x34),
        "Semicolon" => scan(0x27),
        "Apostrophe" => scan(0x28),
        "Grave" => scan(0x29),
        "Insert" => Code::Scan { code: 0x52, extended: true },
        "Delete" => Code::Scan { code: 0x53, extended: true },
        "Equals" => scan(0x0D),
        // The game ignores the virtual Print Screen key; it needs this.
        "PrintScreen" => Code::Scan { code: 0x37, extended: true },
        "VolumeMute" => Code::Virtual(0xAD),
        "VolumeDown" => Code::Virtual(0xAE),
        "VolumeUp" => Code::Virtual(0xAF),
        _ => return None,
    })
}

impl Stroke {
    /// Parses names like "N", "Num7" or "LAlt+1".
    pub fn parse(text: &str) -> Result<Stroke, String> {
        text.split('+')
            .map(|part| code(part.trim()).ok_or_else(|| format!("unknown key {part:?} in {text:?}")))
            .collect::<Result<Vec<_>, _>>()
            .map(Stroke)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_keys_in_the_layout() {
        assert_eq!(Stroke::parse("N").unwrap().0, [scan(0x31)]);
        assert_eq!(Stroke::parse("L").unwrap().0, [scan(0x26)]);
        assert_eq!(Stroke::parse("1").unwrap().0, [scan(0x02)]);
        assert_eq!(Stroke::parse("Num1").unwrap().0, [scan(0x4F)]);
        assert_eq!(Stroke::parse("Num0").unwrap().0, [scan(0x52)]);
        assert_eq!(Stroke::parse("F2").unwrap().0, [scan(0x3C)]);
        assert_eq!(Stroke::parse("LAlt+J").unwrap().0, [scan(0x38), scan(0x24)]);
        assert_eq!(Stroke::parse("PrintScreen").unwrap().0, [Code::Scan { code: 0x37, extended: true }]);
        // Insert and Delete share scan codes with Num0 and Decimal; only the
        // extended flag tells them apart.
        assert_eq!(Stroke::parse("Insert").unwrap().0, [Code::Scan { code: 0x52, extended: true }]);
        assert_eq!(Stroke::parse("Period").unwrap().0, [scan(0x34)]);
        assert!(Stroke::parse("RAlt+Banana").is_err());
    }
}

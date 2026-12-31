//! Global keyboard shortcuts as people write them, such as `Ctrl+Alt+D`.

use std::fmt;

// The MOD_* values RegisterHotKey takes.
pub const ALT: u32 = 1;
pub const CONTROL: u32 = 2;
pub const SHIFT: u32 = 4;
pub const WIN: u32 = 8;

const MODIFIERS: [(&str, u32); 4] = [
    ("Ctrl", CONTROL),
    ("Alt", ALT),
    ("Shift", SHIFT),
    ("Win", WIN),
];
/// Virtual-key codes with a name of their own. Punctuation is left out because its codes mean
/// different characters on each keyboard layout.
const KEYS: [(&str, u32); 14] = [
    ("Space", 0x20),
    ("Tab", 0x09),
    ("Enter", 0x0D),
    ("Insert", 0x2D),
    ("Delete", 0x2E),
    ("Home", 0x24),
    ("End", 0x23),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
    ("Pause", 0x13),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub modifiers: u32,
    pub key: u32,
}

impl Hotkey {
    /// A combination that can work everywhere without taking a key people type with: only the
    /// function keys may go without Ctrl, Alt or Win.
    pub fn new(modifiers: u32, key: u32) -> Option<Self> {
        let function = (0x70..=0x87).contains(&key);
        (key_name(key).is_some() && (function || modifiers & (CONTROL | ALT | WIN) != 0))
            .then_some(Self { modifiers, key })
    }

    pub fn parse(text: &str) -> Option<Self> {
        let (mut modifiers, mut key) = (0, None);
        for part in text.split('+').map(str::trim) {
            let named = MODIFIERS
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(part))
                .map(|(_, value)| *value)
                .or_else(|| part.eq_ignore_ascii_case("Control").then_some(CONTROL));
            match named {
                Some(modifier) => modifiers |= modifier,
                None if key.is_none() => key = Some(key_code(part)?),
                None => return None,
            }
        }
        Self::new(modifiers, key?)
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        for (name, value) in MODIFIERS {
            if self.modifiers & value != 0 {
                write!(formatter, "{name}+")?;
            }
        }
        formatter.write_str(&key_name(self.key).unwrap_or_default())
    }
}

fn key_name(key: u32) -> Option<String> {
    match key {
        // Letters and digits share their ASCII codes.
        0x30..=0x39 | 0x41..=0x5A => Some(char::from(key as u8).to_string()),
        0x60..=0x69 => Some(format!("Num{}", key - 0x60)),
        0x70..=0x87 => Some(format!("F{}", key - 0x6F)),
        _ => KEYS
            .iter()
            .find(|(_, code)| *code == key)
            .map(|(name, _)| (*name).into()),
    }
}

fn key_code(name: &str) -> Option<u32> {
    if let [character] = name.as_bytes() {
        return character
            .is_ascii_alphanumeric()
            .then(|| u32::from(character.to_ascii_uppercase()));
    }
    let upper = name.to_ascii_uppercase();
    let number = |prefix: &str| upper.strip_prefix(prefix)?.parse::<u32>().ok();
    if let Some(number) = number("NUM") {
        return (number <= 9).then_some(0x60 + number);
    }
    if let Some(number) = number("F") {
        return (1..=24).contains(&number).then_some(0x6F + number);
    }
    KEYS.iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(name))
        .map(|(_, code)| *code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_survives_being_written_and_read_back() {
        let mut keys = 0;
        for key in 0..=0xFF {
            if let Some(hotkey) = Hotkey::new(CONTROL | SHIFT, key) {
                assert_eq!(Hotkey::parse(&hotkey.to_string()), Some(hotkey));
                keys += 1;
            }
        }
        assert_eq!(keys, 26 + 10 + 10 + 24 + KEYS.len());
        let written = Hotkey::parse("win + shift+control+ALT + pagedown").unwrap();
        assert_eq!(written.to_string(), "Ctrl+Alt+Shift+Win+PageDown");
    }

    #[test]
    fn keys_people_type_with_need_a_modifier() {
        assert!(Hotkey::parse("F9").is_some() && Hotkey::parse("Shift+F9").is_some());
        for text in [
            "", "D", "Shift+D", "Ctrl+", "Ctrl", "Ctrl+A+B", "Ctrl+ñ", "Ctrl+F25",
        ] {
            assert_eq!(Hotkey::parse(text), None, "{text}");
        }
    }
}

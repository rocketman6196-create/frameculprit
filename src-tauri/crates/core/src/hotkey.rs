//! Hotkeys written as text ("Alt+F", "Ctrl+Shift+F9"), parsed into what Windows' `RegisterHotKey` needs.

/// `RegisterHotKey` modifier flags.
pub const MOD_ALT: u32 = 0x1;
pub const MOD_CONTROL: u32 = 0x2;
pub const MOD_SHIFT: u32 = 0x4;
pub const MOD_WIN: u32 = 0x8;

pub const DEFAULT: &str = "Alt+F";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    pub modifiers: u32,
    /// Windows virtual-key code.
    pub vk: u32,
}

/// Named keys besides letters, digits and F1–F24.
const NAMED: &[(&str, u32)] = &[
    ("Home", 0x24),
    ("End", 0x23),
    ("Insert", 0x2D),
    ("Delete", 0x2E),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("Pause", 0x13),
    ("ScrollLock", 0x91),
];

/// Parses "Alt+F". Needs at least one modifier, except for F-keys and the named keys, which work alone.
/// Win+ combinations are refused because Windows reserves most of them.
pub fn parse(text: &str) -> Result<Hotkey, String> {
    let parts: Vec<&str> = text.split('+').map(str::trim).filter(|p| !p.is_empty()).collect();
    let Some((key, mods)) = parts.split_last() else { return Err("Press a key combination.".into()) };

    let mut modifiers = 0;
    for m in mods {
        modifiers |= match m.to_ascii_lowercase().as_str() {
            "alt" => MOD_ALT,
            "ctrl" | "control" => MOD_CONTROL,
            "shift" => MOD_SHIFT,
            "win" => return Err("Windows reserves most Win+ shortcuts; use Ctrl, Alt or Shift.".into()),
            _ => return Err(format!("\"{m}\" isn't a modifier key.")),
        };
    }

    let k = key.to_ascii_uppercase();
    let (vk, alone_ok) = if k.len() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()) {
        (k.as_bytes()[0] as u32, false)
    } else if let Some(n) = k.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=24).contains(n)) {
        (0x70 + n - 1, true)
    } else if let Some(&(_, vk)) = NAMED.iter().find(|(name, _)| name.eq_ignore_ascii_case(key)) {
        (vk, true)
    } else {
        return Err(format!("FrameCulprit can't use \"{key}\" as a hotkey. Use a letter, digit or F-key."));
    };
    if modifiers == 0 && !alone_ok {
        return Err("Add Ctrl, Alt or Shift so the key still types normally.".into());
    }
    Ok(Hotkey { modifiers, vk })
}

/// The canonical spelling: "Ctrl+Alt+Shift+Key".
pub fn format(h: Hotkey) -> String {
    let mut out = String::new();
    for (flag, name) in [(MOD_CONTROL, "Ctrl"), (MOD_ALT, "Alt"), (MOD_SHIFT, "Shift")] {
        if h.modifiers & flag != 0 {
            out.push_str(name);
            out.push('+');
        }
    }
    let key = match h.vk {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(h.vk).map(String::from).unwrap_or_default(),
        0x70..=0x87 => format!("F{}", h.vk - 0x70 + 1),
        vk => NAMED.iter().find(|(_, v)| *v == vk).map_or_else(String::new, |(n, _)| (*n).to_owned()),
    };
    out.push_str(&key);
    out
}

/// Cleans up what the user typed, or falls back to the default.
pub fn normalize(text: &str) -> String {
    parse(text).map(format).unwrap_or_else(|_| DEFAULT.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats() {
        assert_eq!(parse("Alt+F"), Ok(Hotkey { modifiers: MOD_ALT, vk: 0x46 }));
        assert_eq!(parse(" ctrl + shift + f9 "), Ok(Hotkey { modifiers: MOD_CONTROL | MOD_SHIFT, vk: 0x78 }));
        assert_eq!(parse("F12"), Ok(Hotkey { modifiers: 0, vk: 0x7B }));
        assert_eq!(parse("Ctrl+7").unwrap().vk, 0x37);
        assert_eq!(format(parse("shift+alt+ctrl+o").unwrap()), "Ctrl+Alt+Shift+O");
        assert_eq!(format(parse("pageup").unwrap()), "PageUp");
    }

    #[test]
    fn refuses_bad_combinations() {
        assert!(parse("F").unwrap_err().contains("Add Ctrl, Alt or Shift"));
        assert!(parse("Win+F").is_err());
        assert!(parse("Alt+Space").is_err());
        assert!(parse("Hyper+F").is_err());
        assert!(parse("").is_err());
        assert!(parse("F25").is_err());
    }

    #[test]
    fn normalizes_or_falls_back() {
        assert_eq!(normalize("alt+f"), "Alt+F");
        assert_eq!(normalize("nonsense"), DEFAULT);
    }
}

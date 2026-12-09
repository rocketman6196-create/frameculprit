//! The FPS limiter: a per-game frame-rate cap written into the graphics driver's own profile for that game, the
//! way NVIDIA Control Panel's "Max Frame Rate" does it. The driver enforces it; FrameCulprit never touches the game.
//! Only NVIDIA exposes this per game through a public API (NVAPI driver settings); on AMD and Intel the UI says
//! where to set it.

use serde::Serialize;
use ts_rs::TS;

/// NVAPI's "Frame Rate Limiter" setting (`FRL_FPS_ID` in NvApiDriverSettings.h): 0 is off, up to 1023.
pub const NV_FRL_FPS_ID: u32 = 0x1083_5002;
pub const NV_FRL_MAX: u32 = 1023;

/// What the profile editor shows next to "Set this cap in the graphics driver".
#[derive(Debug, Clone, PartialEq, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DriverCapStatus {
    /// The driver cap can be read and written on this PC (NVIDIA).
    pub supported: bool,
    /// The cap the driver applies to this game now; `None` when there isn't one.
    pub current: Option<u32>,
    /// Why it isn't supported, or where to set it instead.
    pub message: Option<String>,
}

/// Plain English for an NVAPI status code.
pub fn nv_status_text(code: i32) -> String {
    match code {
        -2 | -6 => "No NVIDIA graphics driver was found.".into(),
        -137 => "The graphics driver needs administrator rights to change this.".into(),
        -160 => "This driver doesn't have that setting.".into(),
        -163 | -166 => "The driver has no profile for this game.".into(),
        -167 => "Another NVIDIA profile already claims this game.".into(),
        c => format!("The NVIDIA driver refused the change (code {c})."),
    }
}

/// What to do on cards FrameCulprit can't set a cap on.
pub fn other_vendor_text(vendor: &str) -> String {
    match vendor {
        "amd" => "Automatic caps need an NVIDIA card. On AMD, open AMD Software \u{2192} Gaming \u{2192} this game, and turn \
on Frame Rate Target Control or Radeon Chill with the same number."
            .into(),
        "intel" => "Automatic caps need an NVIDIA card. On Intel Arc, set the frame limiter for this game in Intel Graphics \
Software."
            .into(),
        _ => "Automatic caps need an NVIDIA card. Use the game's own frame-rate limit instead.".into(),
    }
}

/// A process name that's safe to pass on a command line and to the driver: `name.exe`, no path, no quotes.
pub fn valid_exe(exe: &str) -> bool {
    let lower = exe.to_ascii_lowercase();
    lower.ends_with(".exe")
        && lower.len() > 4
        && lower.len() <= 200
        && !exe.chars().any(|c| matches!(c, '\\' | '/' | ':' | '"' | '*' | '?' | '<' | '>' | '|') || c.is_control())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_names_are_checked() {
        assert!(valid_exe("cs2.exe"));
        assert!(valid_exe("Grand Theft Auto V.exe"));
        assert!(!valid_exe(r"C:\Games\cs2.exe"));
        assert!(!valid_exe("cs2.exe\" --evil"));
        assert!(!valid_exe("cs2"));
        assert!(!valid_exe(".exe"));
    }

    #[test]
    fn statuses_read_as_sentences() {
        assert!(nv_status_text(-137).contains("administrator"));
        assert!(nv_status_text(-6).contains("No NVIDIA"));
        assert!(nv_status_text(-99).contains("-99"));
        assert!(other_vendor_text("amd").contains("Radeon Chill"));
    }
}

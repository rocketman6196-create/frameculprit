//! The FPS limiter in the app: per-game caps in the NVIDIA driver's profile, written when a game's profile is
//! saved with "Set this cap in the graphics driver". The driver keeps and enforces it whether or not FrameCulprit
//! runs, so there's nothing to apply at game start or undo at the end.
//!
//! Most drivers only accept the change from an administrator. When FrameCulprit isn't elevated it runs itself once,
//! elevated and hidden, with `--nv-fps-cap <exe> <fps>` (one UAC prompt); that copy does only this and exits.

use frameculprit_core::limiter::{DriverCapStatus, other_vendor_text, valid_exe};

use crate::win::{elevation, nvdrs};

pub const HELPER_ARG: &str = "--nv-fps-cap";

/// What the profile editor shows for this game.
pub fn status(exe: &str, gpu_vendor: Option<&str>) -> DriverCapStatus {
    if !valid_exe(exe) {
        return DriverCapStatus {
            message: Some("Driver caps are per game; the default profile can't have one.".into()),
            ..Default::default()
        };
    }
    match nvdrs::fps_cap(exe) {
        Ok(current) => DriverCapStatus { supported: true, current, message: None },
        Err(_) => DriverCapStatus { message: Some(other_vendor_text(gpu_vendor.unwrap_or(""))), ..Default::default() },
    }
}

/// Sets (or with `None`, removes) the game's driver cap; may show one UAC prompt. Returns what happened.
pub fn set(exe: &str, fps: Option<u32>) -> Result<String, String> {
    if !valid_exe(exe) {
        return Err("That isn't a game's process name.".into());
    }
    let result = match nvdrs::set_fps_cap(exe, fps) {
        Err(nvdrs::INVALID_USER_PRIVILEGE) if !elevation::is_elevated() => {
            log::info!("driver cap for {exe} needs admin; asking through UAC");
            let code = elevation::run_self_elevated(&format!("{HELPER_ARG} \"{exe}\" {}", fps.unwrap_or(0)))?;
            if code == 0 { Ok(()) } else { Err(-(code as i32)) }
        }
        r => r,
    };
    match result {
        Ok(()) => {
            log::info!("driver cap for {exe}: {fps:?}");
            Ok(match fps {
                Some(f) => {
                    format!("The NVIDIA driver now caps {exe} at {f} FPS, even when FrameCulprit isn't running.")
                }
                None => format!("Removed the driver cap for {exe}."),
            })
        }
        Err(e) => {
            log::warn!("driver cap for {exe} failed: {e}");
            Err(nvdrs::error_text(e))
        }
    }
}

/// The elevated helper: `frameculprit.exe --nv-fps-cap "<exe>" <fps>`. Returns the process exit code (0, or the
/// NVAPI status without its sign), or `None` when these aren't the helper's arguments.
pub fn run_helper(args: &[String]) -> Option<i32> {
    let i = args.iter().position(|a| a == HELPER_ARG)?;
    let (Some(exe), Some(fps)) = (args.get(i + 1), args.get(i + 2).and_then(|f| f.parse::<u32>().ok())) else {
        return Some(1);
    };
    if !valid_exe(exe) {
        return Some(1);
    }
    Some(match nvdrs::set_fps_cap(exe, (fps > 0).then_some(fps)) {
        Ok(()) => 0,
        Err(e) => e.unsigned_abs() as i32,
    })
}

//! The PC check: reads the facts `frameculprit_core::setup` judges. Every read is a query; nothing is changed.

use frameculprit_core::setup::{
    PowerFacts, SettingsPage, SetupFacts, SetupReport, evaluate, semicolon_flag, smbios_memory,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

use crate::win;

/// Takes about 50 ms, mostly listing display modes, so call it off the main thread.
pub fn run() -> SetupReport {
    let now =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
    evaluate(&facts(), now)
}

fn facts() -> SetupFacts {
    let dword = |key: &str, value: &str| win::registry::hkcu_dword(key, value).map(|v| v != 0);
    SetupFacts {
        monitors: win::display::monitors(),
        gpus: win::devices::gpus(),
        memory: smbios_memory(&win::firmware::smbios()),
        power: power(),
        game_mode: dword(r"Software\Microsoft\GameBar", "AutoGameModeEnabled"),
        // 2 is on, 1 is off.
        hags: win::registry::hklm_dword(r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers", "HwSchMode")
            .map(|v| v == 2),
        windowed_optimizations: win::registry::hkcu_string(
            r"Software\Microsoft\DirectX\UserGpuPreferences",
            "DirectXUserGlobalSettings",
        )
        .and_then(|s| semicolon_flag(&s, "SwapEffectUpgradeEnable")),
        captures: dword(r"Software\Microsoft\Windows\CurrentVersion\GameDVR", "AppCaptureEnabled"),
        background_recording: dword(r"Software\Microsoft\Windows\CurrentVersion\GameDVR", "HistoricalCaptureEnabled"),
        pointer_precision: win::registry::hkcu_string(r"Control Panel\Mouse", "MouseSpeed").map(|s| s != "0"),
        system_drive: system_drive(),
    }
}

fn power() -> PowerFacts {
    let mut status = SYSTEM_POWER_STATUS::default();
    let read = unsafe { GetSystemPowerStatus(&mut status) }.is_ok();
    // BatteryFlag 128: no system battery; 255: unknown.
    let has_battery = (read && status.BatteryFlag != 255).then_some(status.BatteryFlag & 128 == 0);
    let on_battery = read && has_battery == Some(true) && status.ACLineStatus == 0;
    let plans = win::power::list();
    let active = plans.iter().find(|p| p.active);
    let overlay = if on_battery { "ActiveOverlayDcPowerScheme" } else { "ActiveOverlayAcPowerScheme" };
    PowerFacts {
        plan_guid: active.map(|p| p.guid.clone()),
        plan_name: active.map(|p| p.name.clone()),
        overlay_guid: win::registry::hklm_string(r"SYSTEM\CurrentControlSet\Control\Power\User\PowerSchemes", overlay)
            .map(|g| g.trim_matches(['{', '}']).to_ascii_lowercase()),
        has_battery,
        on_battery,
    }
}

fn system_drive() -> Option<(char, u64, u64)> {
    let letter = std::env::var("SystemDrive").ok()?.chars().next()?.to_ascii_uppercase();
    let v = win::storage::volumes().into_iter().find(|v| v.letter.eq_ignore_ascii_case(&letter))?;
    Some((letter, v.total_bytes, v.free_bytes))
}

/// Opens a Windows Settings page through Explorer, so it opens as the user even when FrameCulprit is elevated.
/// Only these fixed addresses can be opened.
pub fn open(page: SettingsPage) -> Result<(), String> {
    let uri = match page {
        SettingsPage::Display => "ms-settings:display-advanced",
        SettingsPage::Graphics => "ms-settings:display-advancedgraphics",
        SettingsPage::GameMode => "ms-settings:gaming-gamemode",
        SettingsPage::Captures => "ms-settings:gaming-gamedvr",
        SettingsPage::Power => "ms-settings:powersleep",
        SettingsPage::Mouse => "ms-settings:mousetouchpad",
        SettingsPage::Storage => "ms-settings:storagesense",
    };
    win::shell_launch::launch(uri, "")
}

#[cfg(test)]
mod tests {
    #[test]
    fn checks_this_pc() {
        let t = std::time::Instant::now();
        let report = super::run();
        eprintln!("{:?} for {} checks", t.elapsed(), report.checks.len());
        for c in &report.checks {
            eprintln!("{:?} [{}] {} — {}", c.status, c.area, c.title, c.detail);
        }
        assert!(report.checks.iter().any(|c| c.id == "ram-speed"));
        assert!(report.checks.iter().any(|c| c.id == "power"));
    }
}

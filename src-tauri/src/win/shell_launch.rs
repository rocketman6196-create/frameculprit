//! Starts a program through the desktop shell (Explorer), so it runs as the signed-in user without admin rights
//! even when FrameCulprit is elevated. This is the documented way for an elevated process to launch an unelevated
//! one: ask the desktop's shell view for its `IShellDispatch2` and call `ShellExecute` on it.

use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch,
    IServiceProvider,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
    CSIDL_DESKTOP, IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellView, IShellWindows,
    SID_STopLevelBrowser, SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellWindows,
};
use windows::core::{BSTR, Interface};

/// Launches `path` with `args` through Explorer. Runs its own COM apartment, so call it from a worker thread.
pub fn launch(path: &str, args: &str) -> Result<(), String> {
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = launch_inner(path, args).map_err(|e| format!("Explorer couldn't start it ({e})."));
        if init.is_ok() {
            CoUninitialize();
        }
        result
    }
}

unsafe fn launch_inner(path: &str, args: &str) -> windows::core::Result<()> {
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let desktop = VARIANT::from(CSIDL_DESKTOP as i32);
        let mut hwnd = 0i32;
        let found: IDispatch =
            windows.FindWindowSW(&desktop, &VARIANT::default(), SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)?;
        let provider: IServiceProvider = found.cast()?;
        let browser: IShellBrowser = provider.QueryService(&SID_STopLevelBrowser)?;
        let view: IShellView = browser.QueryActiveShellView()?;
        let background: IDispatch = view.GetItemObject(SVGIO_BACKGROUND)?;
        let folder: IShellFolderViewDual = background.cast()?;
        let shell: IShellDispatch2 = folder.Application()?.cast()?;

        let dir = std::path::Path::new(path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        shell.ShellExecute(
            &BSTR::from(path),
            &VARIANT::from(BSTR::from(args)),
            &VARIANT::from(BSTR::from(dir)),
            &VARIANT::from(BSTR::from("open")),
            // SW_SHOWNORMAL; sync clients go straight to the tray anyway.
            &VARIANT::from(1i32),
        )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn launches_through_explorer() {
        let marker = std::env::temp_dir().join(format!("frameculprit-shell-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        let ps = format!(r"{}\System32\WindowsPowerShell\v1.0\powershell.exe", std::env::var("WINDIR").unwrap());
        let args =
            format!("-NoProfile -WindowStyle Hidden -Command \"Set-Content -Path '{}' -Value ok\"", marker.display());
        super::launch(&ps, &args).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while !marker.exists() {
            assert!(std::time::Instant::now() < deadline, "the launched program never ran");
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let _ = std::fs::remove_file(&marker);
    }
}

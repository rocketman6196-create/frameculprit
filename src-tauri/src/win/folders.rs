//! The user's Documents and Pictures folders (wherever they've been moved, OneDrive included), where FrameCulprit
//! saves session CSVs and share images.

use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;

use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOLDERID_Documents, FOLDERID_Pictures,
    FOLDERID_Videos, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem,
    KF_FLAG_DEFAULT, SHCreateItemFromParsingName, SHFILEOPSTRUCTW, SHFileOperationW, SHGetKnownFolderPath,
    SIGDN_FILESYSPATH,
};
use windows::core::GUID;
use windows::core::HSTRING;

fn known(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        path.map(PathBuf::from)
    }
}

/// The app's folder inside one of the user's folders.
const FOLDER: &str = "FrameCulprit";
/// Its name while the app was called Hitchwise (until 1.1.0).
const FORMER_FOLDER: &str = "Hitchwise";

/// `base\FrameCulprit`. A folder left under the former name is renamed the first time, so CSVs, share images
/// and clips from before stay in the one place the app opens. If Windows refuses (a file in it is open), the old
/// folder stays as it is and a new one is used.
fn named(base: PathBuf) -> PathBuf {
    let dir = base.join(FOLDER);
    let former = base.join(FORMER_FOLDER);
    if !dir.exists() && former.is_dir() {
        let _ = std::fs::rename(&former, &dir);
    }
    dir
}

/// `Documents\FrameCulprit\<sub>`, created if needed.
pub fn documents(sub: &str) -> Result<PathBuf, String> {
    let dir = named(known(&FOLDERID_Documents).ok_or("The Documents folder couldn't be found.")?).join(sub);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
    Ok(dir)
}

/// `Pictures\FrameCulprit`, created if needed.
pub fn pictures() -> Result<PathBuf, String> {
    let dir = named(known(&FOLDERID_Pictures).ok_or("The Pictures folder couldn't be found.")?);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
    Ok(dir)
}

/// `Videos\FrameCulprit`, created if needed: where clips and recordings go by default.
pub fn videos() -> Result<PathBuf, String> {
    let dir = named(known(&FOLDERID_Videos).ok_or("The Videos folder couldn't be found.")?);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
    Ok(dir)
}

/// Free space for this user on the drive holding `dir`.
pub fn free_bytes(dir: &std::path::Path) -> Option<u64> {
    let mut free = 0u64;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(dir.as_os_str()), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

/// Asks the user for a folder with Windows' own dialog, opened on `start` when that folder exists. `Ok(None)`
/// when they cancelled. `owner` is the window the dialog belongs to (its handle as a number, so it can cross
/// threads). Runs its own COM apartment and blocks until the dialog closes, so call it from a worker thread.
pub fn pick(owner: Option<isize>, title: &str, start: Option<&std::path::Path>) -> Result<Option<PathBuf>, String> {
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = pick_inner(owner, title, start);
        if init.is_ok() {
            CoUninitialize();
        }
        match result {
            Ok(path) => Ok(Some(path)),
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Ok(None),
            Err(e) => Err(format!("Windows couldn't show the folder dialog ({e}).")),
        }
    }
}

unsafe fn pick_inner(
    owner: Option<isize>,
    title: &str,
    start: Option<&std::path::Path>,
) -> windows::core::Result<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        // Folders only, and only real ones: a library or "This PC" has no path to save into.
        dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
        dialog.SetTitle(&HSTRING::from(title))?;
        if let Some(dir) = start.filter(|d| d.is_dir()) {
            // Where it opens is a convenience; a folder that can't be turned into a shell item is just skipped.
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(dir.as_os_str()), None) {
                let _ = dialog.SetFolder(&item);
            }
        }
        dialog.Show(owner.map(|h| HWND(h as *mut core::ffi::c_void)))?;
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = name.to_string().map(PathBuf::from);
        CoTaskMemFree(Some(name.0 as *const _));
        path.map_err(|_| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))
    }
}

/// Moves a file to the Recycle Bin, so a deletion can be undone there. No Windows dialog of its own: the window
/// asked first.
pub fn recycle(path: &std::path::Path) -> Result<(), String> {
    // A list of paths, each ending in a null, with one more null after the last.
    let mut from: Vec<u16> = path.as_os_str().encode_wide().collect();
    from.extend([0, 0]);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: windows::core::PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT).0 as u16,
        ..Default::default()
    };
    let code = unsafe { SHFileOperationW(&mut op) };
    if code != 0 || op.fAnyOperationsAborted.as_bool() {
        return Err(format!("Windows couldn't move it to the Recycle Bin (error {code:#x}). Is it open in a player?"));
    }
    Ok(())
}

/// Opens Explorer with the file selected.
pub fn reveal(path: &str) -> Result<(), String> {
    let explorer = format!(r"{}\explorer.exe", std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into()));
    super::shell_launch::launch(&explorer, &format!("/select,\"{path}\""))
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_documents_and_pictures() {
        let d = super::known(&windows::Win32::UI::Shell::FOLDERID_Documents).unwrap();
        assert!(d.is_absolute(), "{d:?}");
        assert!(super::known(&windows::Win32::UI::Shell::FOLDERID_Pictures).unwrap().is_absolute());
    }
}

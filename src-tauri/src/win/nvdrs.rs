//! NVIDIA driver settings (NVAPI "DRS"): reads and writes the "Frame Rate Limiter" (Max Frame Rate) for one game in
//! the driver's own profile for it, as NVIDIA Control Panel does. The driver enforces the cap; nothing touches the
//! game. `nvapi64.dll` ships with every NVIDIA driver and is loaded only when this is used.
//!
//! Layouts, function IDs and status codes are from NVIDIA's public NVAPI headers (github.com/NVIDIA/nvapi, MIT):
//! `nvapi.h` (NVDRS_SETTING_V1 is `#pragma pack(4)`), `nvapi_interface.h` and `NvApiDriverSettings.h`.
//! Writing usually needs administrator rights (NVAPI_INVALID_USER_PRIVILEGE otherwise).

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::OnceLock;

use frameculprit_core::limiter::{NV_FRL_FPS_ID, NV_FRL_MAX, nv_status_text};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{s, w};

const NVAPI_OK: i32 = 0;
const SETTING_NOT_FOUND: i32 = -160;
const PROFILE_NOT_FOUND: i32 = -163;
const EXECUTABLE_NOT_FOUND: i32 = -166;
pub const INVALID_USER_PRIVILEGE: i32 = -137;

const ID_INITIALIZE: u32 = 0x0150_e828;
const ID_CREATE_SESSION: u32 = 0x0694_d52e;
const ID_DESTROY_SESSION: u32 = 0xdad9_cff8;
const ID_LOAD_SETTINGS: u32 = 0x375d_bd6b;
const ID_SAVE_SETTINGS: u32 = 0xfcbc_7e14;
const ID_FIND_APPLICATION: u32 = 0xeee5_66b2;
const ID_FIND_PROFILE: u32 = 0x7e4a_9a0b;
const ID_CREATE_PROFILE: u32 = 0xcc17_6068;
const ID_CREATE_APPLICATION: u32 = 0x4347_a9de;
const ID_SET_SETTING: u32 = 0x577d_d202;
const ID_GET_SETTING: u32 = 0x73bf_8338;
const ID_DELETE_PROFILE_SETTING: u32 = 0xe4a2_6362;
const ID_DELETE_PROFILE: u32 = 0x1709_3206;
const ID_GET_PROFILE_INFO: u32 = 0x61cd_6fd6;

/// Profiles FrameCulprit creates are named this, so it only ever deletes its own.
const OWN_PREFIX: &str = "FrameCulprit: ";
/// What they were named while the app was called FrameSense, then Hitchwise. They stay in the driver, so they
/// still count as its own and can be replaced or removed.
const FORMER_PREFIXES: [&str; 2] = ["FrameSense: ", "Hitchwise: "];

fn own_name(name: &str) -> bool {
    name.starts_with(OWN_PREFIX) || FORMER_PREFIXES.iter().any(|former| name.starts_with(former))
}

const STRING_MAX: usize = 2048;
type UnicodeString = [u16; STRING_MAX];

/// NVDRS_SETTING_V1 under `#pragma pack(push, 4)`: each value union is 4100 bytes (NVDRS_BINARY_SETTING).
#[repr(C)]
struct Setting {
    version: u32,
    setting_name: UnicodeString,
    setting_id: u32,
    setting_type: u32,
    setting_location: u32,
    is_current_predefined: u32,
    is_predefined_valid: u32,
    predefined: [u32; 1025],
    current: [u32; 1025],
}

/// NVDRS_APPLICATION_V4.
#[repr(C)]
struct Application {
    version: u32,
    is_predefined: u32,
    app_name: UnicodeString,
    user_friendly_name: UnicodeString,
    launcher: UnicodeString,
    file_in_folder: UnicodeString,
    flags: u32,
    command_line: UnicodeString,
}

/// NVDRS_PROFILE_V1.
#[repr(C)]
struct Profile {
    version: u32,
    profile_name: UnicodeString,
    gpu_support: u32,
    is_predefined: u32,
    num_of_apps: u32,
    num_of_settings: u32,
}

const fn version<T>(v: u32) -> u32 {
    size_of::<T>() as u32 | (v << 16)
}

type Session = *mut c_void;
type ProfileHandle = *mut c_void;

#[allow(clippy::type_complexity)]
struct Api {
    create_session: unsafe extern "C" fn(*mut Session) -> i32,
    destroy_session: unsafe extern "C" fn(Session) -> i32,
    load_settings: unsafe extern "C" fn(Session) -> i32,
    save_settings: unsafe extern "C" fn(Session) -> i32,
    find_application: unsafe extern "C" fn(Session, *const u16, *mut ProfileHandle, *mut Application) -> i32,
    find_profile: unsafe extern "C" fn(Session, *const u16, *mut ProfileHandle) -> i32,
    create_profile: unsafe extern "C" fn(Session, *mut Profile, *mut ProfileHandle) -> i32,
    create_application: unsafe extern "C" fn(Session, ProfileHandle, *mut Application) -> i32,
    set_setting: unsafe extern "C" fn(Session, ProfileHandle, *mut Setting) -> i32,
    get_setting: unsafe extern "C" fn(Session, ProfileHandle, u32, *mut Setting) -> i32,
    delete_profile_setting: unsafe extern "C" fn(Session, ProfileHandle, u32) -> i32,
    delete_profile: unsafe extern "C" fn(Session, ProfileHandle) -> i32,
    get_profile_info: unsafe extern "C" fn(Session, ProfileHandle, *mut Profile) -> i32,
}

/// Loads NVAPI once. `Err` with a status code when there's no NVIDIA driver.
// Each transmute's target is the `Api` field it's assigned to, so annotating them would only repeat those types.
#[allow(clippy::missing_transmute_annotations)]
fn api() -> Result<&'static Api, i32> {
    static API: OnceLock<Result<Api, i32>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        // From System32 only, where the driver puts it. This runs elevated, and the folder FrameCulprit is installed
        // in can be written without administrator rights, so a copy placed there must never be the one loaded.
        let lib = LoadLibraryExW(w!("nvapi64.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|_| -2)?;
        let query = GetProcAddress(lib, s!("nvapi_QueryInterface")).ok_or(-2)?;
        let query: unsafe extern "C" fn(u32) -> *mut c_void = std::mem::transmute(query);
        let get = |id: u32| -> Result<*mut c_void, i32> {
            let p = query(id);
            if p.is_null() { Err(-3) } else { Ok(p) }
        };
        let init: unsafe extern "C" fn() -> i32 = std::mem::transmute(get(ID_INITIALIZE)?);
        let status = init();
        if status != NVAPI_OK {
            return Err(status);
        }
        Ok(Api {
            create_session: std::mem::transmute(get(ID_CREATE_SESSION)?),
            destroy_session: std::mem::transmute(get(ID_DESTROY_SESSION)?),
            load_settings: std::mem::transmute(get(ID_LOAD_SETTINGS)?),
            save_settings: std::mem::transmute(get(ID_SAVE_SETTINGS)?),
            find_application: std::mem::transmute(get(ID_FIND_APPLICATION)?),
            find_profile: std::mem::transmute(get(ID_FIND_PROFILE)?),
            create_profile: std::mem::transmute(get(ID_CREATE_PROFILE)?),
            create_application: std::mem::transmute(get(ID_CREATE_APPLICATION)?),
            set_setting: std::mem::transmute(get(ID_SET_SETTING)?),
            get_setting: std::mem::transmute(get(ID_GET_SETTING)?),
            delete_profile_setting: std::mem::transmute(get(ID_DELETE_PROFILE_SETTING)?),
            delete_profile: std::mem::transmute(get(ID_DELETE_PROFILE)?),
            get_profile_info: std::mem::transmute(get(ID_GET_PROFILE_INFO)?),
        })
    })
    .as_ref()
    .map_err(|e| *e)
}

/// A DRS session with the driver's settings loaded, destroyed on drop.
struct Drs {
    api: &'static Api,
    session: Session,
}

impl Drs {
    fn open() -> Result<Self, i32> {
        let api = api()?;
        let mut session: Session = std::ptr::null_mut();
        check(unsafe { (api.create_session)(&mut session) })?;
        let drs = Self { api, session };
        check(unsafe { (api.load_settings)(session) })?;
        Ok(drs)
    }

    /// The profile the driver uses for this executable, if it has one.
    fn profile_of(&self, exe: &str) -> Result<Option<ProfileHandle>, i32> {
        let name = unicode(exe);
        let mut app: Box<Application> = zeroed_box();
        app.version = version::<Application>(4);
        let mut profile: ProfileHandle = std::ptr::null_mut();
        match unsafe { (self.api.find_application)(self.session, name.as_ptr(), &mut profile, &mut *app) } {
            NVAPI_OK => Ok(Some(profile)),
            EXECUTABLE_NOT_FOUND | PROFILE_NOT_FOUND => Ok(None),
            e => Err(e),
        }
    }

    fn frame_limit(&self, profile: ProfileHandle) -> Result<Option<u32>, i32> {
        let mut setting: Box<Setting> = zeroed_box();
        setting.version = version::<Setting>(1);
        match unsafe { (self.api.get_setting)(self.session, profile, NV_FRL_FPS_ID, &mut *setting) } {
            NVAPI_OK => Ok(Some(setting.current[0]).filter(|v| *v > 0)),
            SETTING_NOT_FOUND => Ok(None),
            e => Err(e),
        }
    }

    /// Whether FrameCulprit created this profile (and so may delete it).
    fn is_own(&self, profile: ProfileHandle) -> bool {
        let mut info: Box<Profile> = zeroed_box();
        info.version = version::<Profile>(1);
        if unsafe { (self.api.get_profile_info)(self.session, profile, &mut *info) } != NVAPI_OK {
            return false;
        }
        let len = info.profile_name.iter().position(|&c| c == 0).unwrap_or(STRING_MAX);
        own_name(&String::from_utf16_lossy(&info.profile_name[..len])) && info.is_predefined == 0
    }

    /// The game's own profile, creating "FrameCulprit: <exe>" with the game in it when the driver has none.
    fn profile_for_writing(&self, exe: &str) -> Result<ProfileHandle, i32> {
        if let Some(p) = self.profile_of(exe)? {
            return Ok(p);
        }
        let name = format!("{OWN_PREFIX}{exe}");
        let mut handle: ProfileHandle = std::ptr::null_mut();
        let found = unsafe { (self.api.find_profile)(self.session, unicode(&name).as_ptr(), &mut handle) };
        if found != NVAPI_OK {
            let mut profile: Box<Profile> = zeroed_box();
            profile.version = version::<Profile>(1);
            copy_into(&mut profile.profile_name, &name);
            check(unsafe { (self.api.create_profile)(self.session, &mut *profile, &mut handle) })?;
        }
        let mut app: Box<Application> = zeroed_box();
        app.version = version::<Application>(4);
        copy_into(&mut app.app_name, exe);
        copy_into(&mut app.user_friendly_name, exe);
        check(unsafe { (self.api.create_application)(self.session, handle, &mut *app) })?;
        Ok(handle)
    }
}

impl Drop for Drs {
    fn drop(&mut self) {
        unsafe {
            (self.api.destroy_session)(self.session);
        }
    }
}

fn check(status: i32) -> Result<(), i32> {
    if status == NVAPI_OK { Ok(()) } else { Err(status) }
}

/// Zero-initialised on the heap: these structs are 4–20 KB.
fn zeroed_box<T>() -> Box<T> {
    // SAFETY: every field of the NVAPI structs above is an integer or an integer array, for which zero is valid.
    unsafe { Box::new(std::mem::zeroed()) }
}

fn unicode(s: &str) -> Box<UnicodeString> {
    let mut buf: Box<UnicodeString> = Box::new([0; STRING_MAX]);
    copy_into(&mut buf, s);
    buf
}

fn copy_into(buf: &mut UnicodeString, s: &str) {
    for (slot, c) in buf.iter_mut().take(STRING_MAX - 1).zip(s.encode_utf16()) {
        *slot = c;
    }
}

/// The cap the NVIDIA driver applies to this game now. `Err` is an NVAPI status (no NVIDIA driver, say).
pub fn fps_cap(exe: &str) -> Result<Option<u32>, i32> {
    let drs = Drs::open()?;
    match drs.profile_of(&exe.to_ascii_lowercase())? {
        Some(p) => drs.frame_limit(p),
        None => Ok(None),
    }
}

/// Sets the game's cap in the driver (`None` removes FrameCulprit's cap and leaves the driver's default). Needs
/// administrator rights on most drivers: `Err(INVALID_USER_PRIVILEGE)` otherwise.
pub fn set_fps_cap(exe: &str, fps: Option<u32>) -> Result<(), i32> {
    let exe = exe.to_ascii_lowercase();
    let drs = Drs::open()?;
    match fps {
        Some(fps) => {
            let profile = drs.profile_for_writing(&exe)?;
            let mut setting: Box<Setting> = zeroed_box();
            setting.version = version::<Setting>(1);
            setting.setting_id = NV_FRL_FPS_ID;
            setting.setting_type = 0; // NVDRS_DWORD_TYPE
            setting.current[0] = fps.min(NV_FRL_MAX);
            check(unsafe { (drs.api.set_setting)(drs.session, profile, &mut *setting) })?;
        }
        None => {
            let Some(profile) = drs.profile_of(&exe)? else { return Ok(()) };
            if drs.is_own(profile) {
                // FrameCulprit made this profile only to hold the cap; take it away entirely.
                check(unsafe { (drs.api.delete_profile)(drs.session, profile) })?;
            } else {
                match unsafe { (drs.api.delete_profile_setting)(drs.session, profile, NV_FRL_FPS_ID) } {
                    NVAPI_OK | SETTING_NOT_FOUND => {}
                    e => return Err(e),
                }
            }
        }
    }
    check(unsafe { (drs.api.save_settings)(drs.session) })
}

/// Plain English for a failure.
pub fn error_text(status: i32) -> String {
    nv_status_text(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sizes from nvapi.h: a wrong one would make the driver read or write past our buffers.
    #[test]
    fn struct_sizes_match_nvapi() {
        assert_eq!(size_of::<Setting>(), 12_320, "NVDRS_SETTING_V1, pack(4)");
        assert_eq!(size_of::<Application>(), 20_492, "NVDRS_APPLICATION_V4");
        assert_eq!(size_of::<Profile>(), 4_116, "NVDRS_PROFILE_V1");
        assert_eq!(version::<Setting>(1), 12_320 | 0x1_0000);
        assert_eq!(version::<Application>(4), 20_492 | 0x4_0000);
    }

    /// Writes a cap for a made-up executable and removes it again. Needs an NVIDIA driver and, on most drivers,
    /// admin: run it from an elevated terminal with `cargo test -p frameculprit --lib nvdrs -- --ignored`.
    #[test]
    #[ignore]
    fn writes_and_removes_a_cap() {
        let exe = "frameculprit-limiter-test.exe";
        match set_fps_cap(exe, Some(141)) {
            Err(INVALID_USER_PRIVILEGE) => panic!("needs admin"),
            r => r.unwrap(),
        }
        assert_eq!(fps_cap(exe), Ok(Some(141)));
        set_fps_cap(exe, None).unwrap();
        assert_eq!(fps_cap(exe), Ok(None), "the FrameCulprit profile is gone");
    }

    /// Read-only, so it's safe on any PC: NVIDIA machines report a cap or none, others an NVAPI error.
    #[test]
    fn reads_a_cap_or_reports_no_driver() {
        match fps_cap("frameculprit-test-nonexistent.exe") {
            Ok(cap) => {
                assert_eq!(cap, None, "an unknown executable has no cap");
                // A game NVIDIA ships a profile for: found, whatever its cap.
                eprintln!("cs2.exe driver cap: {:?}", fps_cap("cs2.exe"));
                assert!(fps_cap("cs2.exe").is_ok());
            }
            Err(e) => assert!(e < 0, "{e}"),
        }
    }
}

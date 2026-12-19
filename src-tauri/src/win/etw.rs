//! Stops a named ETW trace session. PresentMon's session outlives PresentMon if PresentMon is killed rather than
//! stopped, and would keep collecting until reboot, so we stop it ourselves.

use std::mem::size_of;

use windows::Win32::System::Diagnostics::Etw::{
    CONTROLTRACE_HANDLE, ControlTraceW, EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_PROPERTIES,
};
use windows::core::PCWSTR;

use super::wide;

/// Returns `true` if a session with this name was running and is now stopped. Needs the same rights as starting
/// it (admin or "Performance Log Users"); without them it quietly does nothing.
pub fn stop_session(name: &str) -> bool {
    // The properties block is followed by room for the session and log file names.
    const NAME_SPACE: usize = 1024 * 2;
    let total = size_of::<EVENT_TRACE_PROPERTIES>() + NAME_SPACE * 2;
    let mut buffer = vec![0u64; total.div_ceil(8)];
    let props = buffer.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES;
    let name = wide(name);

    unsafe {
        (*props).Wnode.BufferSize = total as u32;
        (*props).LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
        (*props).LogFileNameOffset = (size_of::<EVENT_TRACE_PROPERTIES>() + NAME_SPACE) as u32;
        ControlTraceW(CONTROLTRACE_HANDLE::default(), PCWSTR(name.as_ptr()), props, EVENT_TRACE_CONTROL_STOP).is_ok()
    }
}

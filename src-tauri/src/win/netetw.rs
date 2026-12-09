//! Bytes sent and received per process, from the kernel's own network events (the
//! Microsoft-Windows-Kernel-Network ETW provider). Nothing is captured but the process ID and byte count of each
//! send and receive; packet contents never reach this provider.
//!
//! Starting the session needs admin or membership in "Performance Log Users", like frame capture.

use std::collections::HashMap;
use std::mem::size_of;
use std::sync::Mutex;
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Diagnostics::Etw::{
    CONTROLTRACE_HANDLE, CloseTrace, EVENT_CONTROL_CODE_ENABLE_PROVIDER, EVENT_RECORD, EVENT_TRACE_LOGFILEW,
    EVENT_TRACE_PROPERTIES, EVENT_TRACE_REAL_TIME_MODE, EnableTraceEx2, OpenTraceW, PROCESS_TRACE_MODE_EVENT_RECORD,
    PROCESS_TRACE_MODE_REAL_TIME, ProcessTrace, StartTraceW, TRACE_LEVEL_INFORMATION, WNODE_FLAG_TRACED_GUID,
};
use windows::core::{GUID, PCWSTR, PWSTR};

use super::{etw, wide};

/// Our own session name, separate from PresentMon's.
pub const SESSION: &str = "FrameCulprit-Net";
const PROVIDER: GUID = GUID::from_u128(0x7dd42a49_5329_4832_8dfd_43d979153a88);
/// KERNEL_NETWORK_KEYWORD_IPV4 | KERNEL_NETWORK_KEYWORD_IPV6.
const KEYWORDS: u64 = 0x10 | 0x20;
const INVALID_TRACE: u64 = u64::MAX;

/// Received and sent bytes per process ID since the last `take`.
static BYTES: Mutex<Option<HashMap<u32, (u64, u64)>>> = Mutex::new(None);

pub struct NetTrace {
    thread: Option<JoinHandle<()>>,
}

impl NetTrace {
    /// Starts the session. Fails with a plain-English reason, most often missing permission.
    pub fn start() -> Result<Self, String> {
        // A session left behind by a crashed FrameCulprit would block ours.
        etw::stop_session(SESSION);

        let name = wide(SESSION);
        let total = size_of::<EVENT_TRACE_PROPERTIES>() + name.len() * 2;
        let mut buffer = vec![0u64; total.div_ceil(8)];
        let props = buffer.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES;
        let mut handle = CONTROLTRACE_HANDLE::default();
        unsafe {
            (*props).Wnode.BufferSize = total as u32;
            (*props).Wnode.Flags = WNODE_FLAG_TRACED_GUID;
            (*props).Wnode.ClientContext = 1; // QPC timestamps
            (*props).LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
            (*props).BufferSize = 64; // KB
            (*props).MinimumBuffers = 4;
            (*props).MaximumBuffers = 16;
            (*props).FlushTimer = 1;
            (*props).LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;

            let status = StartTraceW(&mut handle, PCWSTR(name.as_ptr()), props);
            if status != ERROR_SUCCESS {
                return Err(match status.0 {
                    5 => "Per-app bandwidth needs admin rights or one-time permission (Performance Log Users).".into(),
                    e => format!("Windows couldn't start network tracing (error {e})."),
                });
            }
            let status = EnableTraceEx2(
                handle,
                &PROVIDER,
                EVENT_CONTROL_CODE_ENABLE_PROVIDER.0,
                TRACE_LEVEL_INFORMATION as u8,
                KEYWORDS,
                0,
                0,
                None,
            );
            if status != ERROR_SUCCESS {
                etw::stop_session(SESSION);
                return Err(format!("Windows couldn't enable network events (error {}).", status.0));
            }

            let mut logger = wide(SESSION);
            let mut logfile = EVENT_TRACE_LOGFILEW { LoggerName: PWSTR(logger.as_mut_ptr()), ..Default::default() };
            logfile.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
            logfile.Anonymous2.EventRecordCallback = Some(on_event);
            let trace = OpenTraceW(&mut logfile);
            if trace.Value == INVALID_TRACE {
                etw::stop_session(SESSION);
                return Err("Windows couldn't open the network event stream.".into());
            }

            if let Ok(mut b) = BYTES.lock() {
                *b = Some(HashMap::new());
            }
            // ProcessTrace delivers events on this thread until the session stops.
            let thread = thread::Builder::new()
                .name("net-etw".into())
                .spawn(move || {
                    let _ = ProcessTrace(&[trace], None, None);
                    let _ = CloseTrace(trace);
                })
                .map_err(|e| e.to_string())?;
            Ok(Self { thread: Some(thread) })
        }
    }

    /// Bytes per process since the previous call.
    pub fn take(&self) -> HashMap<u32, (u64, u64)> {
        BYTES.lock().ok().and_then(|mut b| b.as_mut().map(std::mem::take)).unwrap_or_default()
    }

    pub fn stop(&mut self) {
        etw::stop_session(SESSION);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        if let Ok(mut b) = BYTES.lock() {
            *b = None;
        }
    }
}

impl Drop for NetTrace {
    fn drop(&mut self) {
        self.stop();
    }
}

/// TCP and UDP send/receive events for IPv4 and IPv6. Each starts with the process ID and the byte count.
fn direction(event_id: u16) -> Option<bool> {
    match event_id {
        // TcpIp/Send (v4, v6), UdpIp/Send (v4, v6)
        10 | 26 | 42 | 58 => Some(true),
        // TcpIp/Recv (v4, v6), UdpIp/Recv (v4, v6)
        11 | 27 | 43 | 59 => Some(false),
        _ => None,
    }
}

unsafe extern "system" fn on_event(record: *mut EVENT_RECORD) {
    let Some(r) = (unsafe { record.as_ref() }) else { return };
    if r.EventHeader.ProviderId != PROVIDER || r.UserDataLength < 8 || r.UserData.is_null() {
        return;
    }
    let Some(sent) = direction(r.EventHeader.EventDescriptor.Id) else { return };
    let data = r.UserData as *const u32;
    let (pid, size) = unsafe { (data.read_unaligned(), data.add(1).read_unaligned()) };
    if let Ok(mut b) = BYTES.lock() {
        if let Some(map) = b.as_mut() {
            let e = map.entry(pid).or_default();
            if sent {
                e.1 += size as u64;
            } else {
                e.0 += size as u64;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_event_ids_to_directions() {
        assert_eq!(direction(10), Some(true));
        assert_eq!(direction(43), Some(false));
        assert_eq!(direction(12), None, "connect events carry no data");
    }

    /// Needs admin or Performance Log Users; without either it must fail cleanly with a reason.
    #[test]
    fn starts_or_explains_why_not() {
        match NetTrace::start() {
            Ok(mut t) => {
                std::thread::sleep(std::time::Duration::from_millis(500));
                let _ = t.take();
                t.stop();
            }
            Err(msg) => assert!(!msg.is_empty()),
        }
    }
}

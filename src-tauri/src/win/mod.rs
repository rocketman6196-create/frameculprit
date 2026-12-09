//! Thin wrappers over the Windows APIs FrameCulprit reads. Every function here is read-only and touches only
//! the OS, never a game process.

pub mod adapters;
pub mod autostart;
pub mod elevation;
pub mod etw;
pub mod firmware;
pub mod close;
pub mod devices;
pub mod display;
pub mod folders;
pub mod foreground;
pub mod gamefile;
pub mod gamewindow;
pub mod gpu_engine;
pub mod hotkey;
pub mod icmp;
pub mod instance;
pub mod job;
pub mod memory;
pub mod netetw;
pub mod netio;
pub mod nvdrs;
pub mod ntquery;
pub mod pdh;
pub mod power;
pub mod priority;
pub mod perf_log_users;
pub mod procinfo;
pub mod qpc;
pub mod session_end;
pub mod registry;
pub mod shell_launch;
pub mod storage;

/// Encodes a string as a null-terminated UTF-16 buffer for Win32 calls.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

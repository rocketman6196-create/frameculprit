//! One ICMP echo ("ping") to the server the user chose. Works without admin.

use std::ffi::c_void;
use std::mem::size_of;
use std::net::Ipv4Addr;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::IpHelper::{ICMP_ECHO_REPLY, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho};

const PAYLOAD: [u8; 32] = *b"FrameCulprit ping. No data here.";

pub struct Icmp(HANDLE);

impl Icmp {
    pub fn open() -> Option<Self> {
        unsafe { IcmpCreateFile() }.ok().map(Self)
    }

    /// Round-trip time in ms, or `None` if no reply came within `timeout_ms`.
    pub fn echo(&self, to: Ipv4Addr, timeout_ms: u32) -> Option<f32> {
        // Room for one reply, its copy of the payload and an ICMP error message.
        let mut reply = [0u64; (size_of::<ICMP_ECHO_REPLY>() + PAYLOAD.len() + 8 + 64).div_ceil(8)];
        let replies = unsafe {
            IcmpSendEcho(
                self.0,
                u32::from_ne_bytes(to.octets()),
                PAYLOAD.as_ptr() as *const c_void,
                PAYLOAD.len() as u16,
                None,
                reply.as_mut_ptr() as *mut c_void,
                (reply.len() * 8) as u32,
                timeout_ms,
            )
        };
        if replies == 0 {
            return None;
        }
        let r = unsafe { &*(reply.as_ptr() as *const ICMP_ECHO_REPLY) };
        // IP_SUCCESS. Windows reports whole milliseconds; under 1 ms shows as 0.
        (r.Status == 0).then_some(r.RoundTripTime as f32)
    }
}

impl Drop for Icmp {
    fn drop(&mut self) {
        let _ = unsafe { IcmpCloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn pings_this_machine() {
        let icmp = super::Icmp::open().unwrap();
        assert!(icmp.echo(std::net::Ipv4Addr::LOCALHOST, 1000).is_some());
        // TEST-NET-1 is reserved and never answers.
        assert_eq!(icmp.echo(std::net::Ipv4Addr::new(192, 0, 2, 1), 300), None);
    }
}

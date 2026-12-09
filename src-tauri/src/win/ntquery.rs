//! Process and per-core CPU snapshots through `NtQuerySystemInformation`.
//!
//! One call returns every process with its CPU times and private working set, without opening a handle to
//! any of them. That matters for games protected by anti-cheat: we never touch their process.

use std::ffi::c_void;
use std::mem::size_of;

use frameculprit_core::cpu::CoreTimes;
use frameculprit_core::footprint::ProcessInfo;
use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS};

const SYSTEM_PROCESS_INFORMATION: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(5);
const SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(8);
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;

#[repr(C)]
#[derive(Clone, Copy)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *const u16,
}

/// Full x64 layout of SYSTEM_PROCESS_INFORMATION (the documented struct hides most fields as Reserved).
#[repr(C)]
#[derive(Clone, Copy)]
struct SystemProcessInformation {
    next_entry_offset: u32,
    number_of_threads: u32,
    working_set_private_size: i64,
    hard_fault_count: u32,
    number_of_threads_high_watermark: u32,
    cycle_time: u64,
    create_time: i64,
    user_time: i64,
    kernel_time: i64,
    image_name: UnicodeString,
    base_priority: i32,
    unique_process_id: usize,
    inherited_from_unique_process_id: usize,
    handle_count: u32,
    session_id: u32,
    unique_process_key: usize,
    peak_virtual_size: usize,
    virtual_size: usize,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
    private_page_count: usize,
    read_operation_count: i64,
    write_operation_count: i64,
    other_operation_count: i64,
    read_transfer_count: i64,
    write_transfer_count: i64,
    other_transfer_count: i64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessorPerformance {
    idle_time: i64,
    kernel_time: i64,
    user_time: i64,
    dpc_time: i64,
    interrupt_time: i64,
    interrupt_count: u32,
}

/// Reuses one buffer across calls so steady-state sampling doesn't allocate.
pub struct NtQuery {
    // u64 elements keep the buffer 8-byte aligned for the structs above.
    buffer: Vec<u64>,
}

impl NtQuery {
    pub fn new() -> Self {
        Self { buffer: vec![0; 128 * 1024] }
    }

    fn query(&mut self, class: SYSTEM_INFORMATION_CLASS) -> Option<usize> {
        for _ in 0..4 {
            let bytes = self.buffer.len() * size_of::<u64>();
            let mut needed = 0u32;
            let status = unsafe {
                NtQuerySystemInformation(class, self.buffer.as_mut_ptr() as *mut c_void, bytes as u32, &mut needed)
            };
            if status.0 >= 0 {
                return Some(needed as usize);
            }
            if status.0 != STATUS_INFO_LENGTH_MISMATCH {
                return None;
            }
            // Processes can start between calls; leave headroom.
            let want = (needed as usize).max(bytes) + 64 * 1024;
            self.buffer.resize(want.div_ceil(size_of::<u64>()), 0);
        }
        None
    }

    pub fn processes(&mut self) -> Option<Vec<ProcessInfo>> {
        let len = self.query(SYSTEM_PROCESS_INFORMATION)?;
        let base = self.buffer.as_ptr() as *const u8;
        let mut out = Vec::with_capacity(400);
        let mut offset = 0usize;

        loop {
            if offset + size_of::<SystemProcessInformation>() > len {
                break;
            }
            // SAFETY: the kernel wrote a chain of entries into the buffer; we bounds-checked the header.
            let entry: SystemProcessInformation =
                unsafe { std::ptr::read_unaligned(base.add(offset) as *const SystemProcessInformation) };

            let pid = entry.unique_process_id as u32;
            let name = if pid == 0 {
                "System Idle Process".to_owned()
            } else {
                read_name(&entry.image_name)
            };

            out.push(ProcessInfo {
                pid,
                parent_pid: entry.inherited_from_unique_process_id as u32,
                name,
                session_id: entry.session_id,
                create_time: entry.create_time,
                cpu_time: entry.user_time + entry.kernel_time,
                private_working_set: entry.working_set_private_size.max(0) as u64,
                io_bytes: (entry.read_transfer_count.max(0) + entry.write_transfer_count.max(0)) as u64,
            });

            if entry.next_entry_offset == 0 {
                break;
            }
            offset += entry.next_entry_offset as usize;
        }

        Some(out)
    }

    /// Per-core times for the current processor group (all cores on machines with up to 64 threads).
    pub fn processor_times(&mut self) -> Option<Vec<CoreTimes>> {
        let len = self.query(SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION)?;
        let count = len / size_of::<ProcessorPerformance>();
        let base = self.buffer.as_ptr() as *const ProcessorPerformance;
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            // SAFETY: `count` entries fit in the `len` bytes the kernel reported.
            let p = unsafe { std::ptr::read_unaligned(base.add(i)) };
            out.push(CoreTimes { idle: p.idle_time, kernel: p.kernel_time, user: p.user_time });
        }
        Some(out)
    }
}

fn read_name(s: &UnicodeString) -> String {
    if s.buffer.is_null() || s.length == 0 {
        return String::new();
    }
    // SAFETY: the kernel points image names into the same buffer, valid until the next query.
    let chars = unsafe { std::slice::from_raw_parts(s.buffer, (s.length / 2) as usize) };
    String::from_utf16_lossy(chars)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn struct_layout_matches_x64_abi() {
        assert_eq!(std::mem::offset_of!(SystemProcessInformation, image_name), 56);
        assert_eq!(std::mem::offset_of!(SystemProcessInformation, unique_process_id), 80);
        assert_eq!(std::mem::offset_of!(SystemProcessInformation, session_id), 100);
        assert_eq!(std::mem::offset_of!(SystemProcessInformation, other_transfer_count), 248);
        assert_eq!(size_of::<SystemProcessInformation>(), 256);
        assert_eq!(size_of::<ProcessorPerformance>(), 48);
    }

    #[test]
    fn finds_own_process() {
        let mut nt = NtQuery::new();
        let procs = nt.processes().expect("query processes");
        let me = procs.iter().find(|p| p.pid == std::process::id()).expect("own pid");
        assert!(me.private_working_set > 0);
        assert!(!me.name.is_empty());
    }

    #[test]
    fn reads_core_times() {
        let mut nt = NtQuery::new();
        let cores = nt.processor_times().expect("query cores");
        assert!(!cores.is_empty());
        assert!(cores.iter().all(|c| c.kernel >= c.idle));
    }
}

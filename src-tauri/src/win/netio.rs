//! Total bytes through the PC's physical network adapters, from the interface counters Windows keeps. This
//! reads local counters only; it sends nothing.

use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, IF_TYPE_SOFTWARE_LOOPBACK, MIB_IF_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;

/// Bytes in plus out since each adapter came up.
pub fn total_bytes() -> Option<u64> {
    in_out_bytes().map(|(rx, tx)| rx.wrapping_add(tx))
}

/// Bytes received and sent since each adapter came up. Filter drivers and virtual adapters are skipped so
/// traffic isn't counted twice.
pub fn in_out_bytes() -> Option<(u64, u64)> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    if unsafe { GetIfTable2(&mut table) }.is_err() || table.is_null() {
        return None;
    }
    // SAFETY: GetIfTable2 returned a table of NumEntries rows, freed below.
    let total = unsafe {
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        rows.iter()
            .filter(|r| {
                let hardware = r.InterfaceAndOperStatusFlags._bitfield & 1 != 0;
                hardware && r.Type != IF_TYPE_SOFTWARE_LOOPBACK && r.OperStatus == IfOperStatusUp
            })
            .fold((0u64, 0u64), |(rx, tx), r| (rx.wrapping_add(r.InOctets), tx.wrapping_add(r.OutOctets)))
    };
    unsafe { FreeMibTable(table as *const _) };
    Some(total)
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_adapter_counters() {
        // Any PC running the tests has at least the table; a machine with no adapter up reports 0.
        assert!(super::total_bytes().is_some());
    }
}

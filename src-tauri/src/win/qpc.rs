//! The performance-counter clock in milliseconds: the same clock PresentMon's `--qpc_time_ms` timestamps use,
//! so frames and FrameCulprit's own activity samples line up exactly.

use std::sync::OnceLock;

use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

pub fn now_ms() -> f64 {
    static FREQ: OnceLock<f64> = OnceLock::new();
    let freq = *FREQ.get_or_init(|| {
        let mut f = 0i64;
        let _ = unsafe { QueryPerformanceFrequency(&mut f) };
        f.max(1) as f64
    });
    let mut count = 0i64;
    let _ = unsafe { QueryPerformanceCounter(&mut count) };
    count as f64 * 1000.0 / freq
}

#[cfg(test)]
mod tests {
    #[test]
    fn advances_with_wall_time() {
        let a = super::now_ms();
        std::thread::sleep(std::time::Duration::from_millis(30));
        let b = super::now_ms();
        assert!((25.0..500.0).contains(&(b - a)), "{a} → {b}");
    }
}

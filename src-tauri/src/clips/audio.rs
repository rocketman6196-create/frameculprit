//! What you hear, for clips: WASAPI loopback capture of the default output device, converted by Windows to 16-bit
//! 48 kHz stereo PCM. Runs on its own thread while clips are capturing; reads only the mixed output, never a game's
//! audio stream.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_LOOPBACK,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    WAVE_FORMAT_PCM, WAVEFORMATEX, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};

pub const SAMPLE_RATE: u32 = 48_000;
pub const CHANNELS: u16 = 2;
pub const BLOCK_ALIGN: usize = 4;
/// Two seconds; older audio is dropped if nobody drains it.
const MAX_BUFFERED: usize = SAMPLE_RATE as usize * BLOCK_ALIGN * 2;

/// PCM captured since the last drain.
#[derive(Default)]
pub struct AudioBuffer {
    data: Mutex<VecDeque<u8>>,
}

impl AudioBuffer {
    /// Takes up to `frames` sample frames.
    pub fn take(&self, frames: usize) -> Vec<u8> {
        let Ok(mut d) = self.data.lock() else { return Vec::new() };
        let n = (frames * BLOCK_ALIGN).min(d.len()) / BLOCK_ALIGN * BLOCK_ALIGN;
        d.drain(..n).collect()
    }

    fn push(&self, bytes: &[u8]) {
        if let Ok(mut d) = self.data.lock() {
            d.extend(bytes);
            let excess = d.len().saturating_sub(MAX_BUFFERED);
            d.drain(..excess - excess % BLOCK_ALIGN);
        }
    }
}

pub struct LoopbackCapture {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl LoopbackCapture {
    pub fn start(buffer: Arc<AudioBuffer>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let thread = std::thread::Builder::new()
            .name("clips-audio".into())
            .spawn(move || {
                if let Err(e) = run(&buffer, &s) {
                    log::warn!("clip audio unavailable: {e}");
                }
            })
            .ok();
        Self { stop, thread }
    }
}

impl Drop for LoopbackCapture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(buffer: &AudioBuffer, stop: &AtomicBool) -> windows::core::Result<()> {
    unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED);
        let result = (|| {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: CHANNELS,
                nSamplesPerSec: SAMPLE_RATE,
                nAvgBytesPerSec: SAMPLE_RATE * BLOCK_ALIGN as u32,
                nBlockAlign: BLOCK_ALIGN as u16,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            // 200 ms buffer; Windows converts the mix format to ours.
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                2_000_000,
                0,
                &format,
                None,
            )?;
            let capture: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(10));
                loop {
                    let packet = capture.GetNextPacketSize()?;
                    if packet == 0 {
                        break;
                    }
                    let mut data = std::ptr::null_mut();
                    let mut frames = 0u32;
                    let mut flags = 0u32;
                    capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                    let len = frames as usize * BLOCK_ALIGN;
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                        buffer.push(&vec![0u8; len]);
                    } else {
                        buffer.push(std::slice::from_raw_parts(data, len));
                    }
                    capture.ReleaseBuffer(frames)?;
                }
            }
            client.Stop()?;
            Ok(())
        })();
        if init.is_ok() {
            CoUninitialize();
        }
        result
    }
}

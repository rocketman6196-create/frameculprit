//! A stand-in game for testing recording and frame timing: a Direct3D 11 window that shows a different, numbered
//! picture at every present. `scripts/check-recording.ps1` reads the numbers back from a recording.
//!
//! ```text
//! cargo run --example test-window -- [options]
//!   --size 1280x720     window size
//!   --seconds 60        closes by itself
//!   --vsync 1           refreshes per present; 0 presents without waiting
//!   --fps 45            paces presents itself (with --vsync 0)
//!   --uneven            frame times swing between half and one and a half times the normal
//!   --generated 1       presents this many extra pictures right after each one, as frame generation does
//!   --still 5           every 10 s the picture stands still for this many seconds
//!   --beep              a short beep each second, as a white square appears: checks sound against picture
//! ```
//!
//! The number is in the top 64 rows: 16 blocks from the left, lowest bit first, white for 1. The rest of the window
//! has a moving bar and, at the bottom, pure red, green, blue, white and grey, to check colours.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDeviceAndSwapChain, ID3D11DeviceContext1,
    ID3D11RenderTargetView, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_DESC, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_SWAP_CHAIN_DESC, DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice1,
};
use windows::Win32::Media::Audio::{
    CALLBACK_NULL, HWAVEOUT, WAVE_FORMAT_PCM, WAVEFORMATEX, WAVEHDR, waveOutOpen, waveOutPrepareHeader, waveOutWrite,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, PostQuitMessage, RegisterClassW,
    WINDOW_EX_STYLE, WM_DESTROY, WM_QUIT, WNDCLASSW, WS_POPUP, WS_VISIBLE,
};
use windows::core::{Interface, Result, w};

extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_DESTROY {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}

fn option(name: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter().position(|a| a == name).map(|i| args.get(i + 1).cloned().unwrap_or_default())
}

fn number(name: &str) -> Option<f64> {
    option(name)?.parse().ok()
}

/// Plays a 1 kHz tone of 60 ms now.
fn beep(out: HWAVEOUT) {
    let pcm: Vec<i16> =
        (0..48 * 60).map(|n| ((n as f64 * std::f64::consts::TAU / 48.0).sin() * 12_000.0) as i16).collect();
    // Leaked on purpose: Windows reads them while the tone plays, and this is a test tool.
    let pcm = pcm.leak();
    let header = Box::leak(Box::new(WAVEHDR {
        lpData: windows::core::PSTR(pcm.as_mut_ptr().cast()),
        dwBufferLength: (pcm.len() * 2) as u32,
        ..Default::default()
    }));
    unsafe {
        waveOutPrepareHeader(out, header, size_of::<WAVEHDR>() as u32);
        waveOutWrite(out, header, size_of::<WAVEHDR>() as u32);
    }
}

fn main() -> Result<()> {
    let (w, h) = option("--size")
        .and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
        .unwrap_or((1280i32, 720i32));
    let seconds = number("--seconds").unwrap_or(60.0);
    let vsync = number("--vsync").unwrap_or(1.0) as u32;
    let interval = number("--fps").map(|f| 1.0 / f);
    let uneven = option("--uneven").is_some();
    let generated = number("--generated").unwrap_or(0.0) as u32;
    let still = number("--still").unwrap_or(0.0);

    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance.into(),
            lpszClassName: w!("FrameCulpritTest"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class.lpszClassName,
            w!("FrameCulprit test window"),
            WS_POPUP | WS_VISIBLE,
            80,
            80,
            w,
            h,
            None,
            None,
            Some(instance.into()),
            None,
        )?;

        let desc = DXGI_SWAP_CHAIN_DESC {
            BufferDesc: DXGI_MODE_DESC {
                Width: w as u32,
                Height: h as u32,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                ..Default::default()
            },
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 3,
            OutputWindow: hwnd,
            Windowed: true.into(),
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            Flags: 0,
        };
        let (mut swap, mut device, mut context) = (None, None, None);
        D3D11CreateDeviceAndSwapChain(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&desc),
            Some(&mut swap),
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        let (Some(swap), Some(device), Some(context)) = (swap, device, context) else { return Ok(()) };
        let context: ID3D11DeviceContext1 = context.cast()?;
        // One frame ahead at most. With Windows' usual three, the white square would show 50 ms after its beep.
        device.cast::<IDXGIDevice1>()?.SetMaximumFrameLatency(1)?;

        let mut out = HWAVEOUT::default();
        let sound = option("--beep").is_some();
        if sound {
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 1,
                nSamplesPerSec: 48_000,
                nAvgBytesPerSec: 96_000,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            waveOutOpen(Some(&mut out), u32::MAX, &format, None, None, CALLBACK_NULL);
        }

        let began = Instant::now();
        let mut next = began;
        let mut n = 0u32;
        let mut beeped = 0;
        let mut flash_until = began;
        while began.elapsed().as_secs_f64() < seconds {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    return Ok(());
                }
                DispatchMessageW(&msg);
            }
            if still > 0.0 && began.elapsed().as_secs_f64() % 10.0 > 10.0 - still {
                std::thread::sleep(Duration::from_millis(5));
                next = Instant::now();
                continue;
            }
            if sound && began.elapsed().as_secs() > beeped {
                beeped = began.elapsed().as_secs();
                flash_until = Instant::now() + Duration::from_millis(60);
                beep(out);
            }
            if let Some(interval) = interval {
                let swing = if uneven { [0.5, 1.5, 1.0, 0.7, 1.3][n as usize % 5] } else { 1.0 };
                next += Duration::from_secs_f64(interval * swing);
                while Instant::now() < next {
                    std::thread::sleep(Duration::from_micros(200));
                }
            }
            for _ in 0..=generated {
                let back: ID3D11Texture2D = swap.GetBuffer(0)?;
                let mut view: Option<ID3D11RenderTargetView> = None;
                device.CreateRenderTargetView(&back, None, Some(&mut view))?;
                let Some(view) = view else { return Ok(()) };
                let fill = |color: [f32; 4], left: i32, top: i32, right: i32, bottom: i32| {
                    context.ClearView(&view, &color, Some(&[RECT { left, top, right, bottom }]));
                };
                context.ClearRenderTargetView(&view, &[0.2, 0.2, 0.2, 1.0]);
                for bit in 0..16 {
                    let on = if n >> bit & 1 == 1 { 1.0 } else { 0.0 };
                    fill([on, on, on, 1.0], bit * w / 16, 0, (bit + 1) * w / 16, 64);
                }
                let x = (n as i32 * 8) % w;
                fill([0.9, 0.7, 0.1, 1.0], x, 80, x + 60, h - 140);
                if Instant::now() < flash_until {
                    fill([1.0; 4], w / 2 - 50, h / 2 - 50, w / 2 + 50, h / 2 + 50);
                }
                let patches = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 1.0, 1.0], [0.5, 0.5, 0.5]];
                for (i, [r, g, b]) in patches.into_iter().enumerate() {
                    let i = i as i32;
                    fill([r, g, b, 1.0], i * w / 5, h - 120, (i + 1) * w / 5, h);
                }
                swap.Present(vsync, DXGI_PRESENT(0)).ok()?;
                n += 1;
            }
        }
        println!("{n} pictures in {:.1} s", began.elapsed().as_secs_f64());
    }
    Ok(())
}

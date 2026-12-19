//! The game's picture, copied on the GPU the moment Windows hands it over.
//!
//! Windows Graphics Capture lends each frame: once the frame callback returns, the same texture is filled with the
//! next picture. An encoder works a few frames behind, so giving it the lent texture records whatever is in there by
//! then: some pictures several times, others never. (That is what happened up to 1.2.1. The file had the right
//! number of frames and a third of the pictures.) So every picture is copied into a texture of our own first.
//!
//! The copy is also the conversion the encoder needs, from the screen's RGB to NV12 in BT.709, done by the GPU's
//! video processor, which scales a resized window into a running recording as well.

use std::mem::ManuallyDrop;

use frameculprit_core::clips;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_TEX2D_VPIV, D3D11_TEX2D_VPOV, D3D11_VIDEO_COLOR,
    D3D11_VIDEO_COLOR_0, D3D11_VIDEO_COLOR_YCbCrA, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
    D3D11_VIDEO_PROCESSOR_COLOR_SPACE, D3D11_VIDEO_PROCESSOR_CONTENT_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_STREAM, D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
    D3D11_VPIV_DIMENSION_TEXTURE2D, D3D11_VPOV_DIMENSION_TEXTURE2D, ID3D11Device, ID3D11DeviceContext,
    ID3D11Multithread, ID3D11Texture2D, ID3D11VideoContext, ID3D11VideoDevice, ID3D11VideoProcessor,
    ID3D11VideoProcessorEnumerator,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_RATIONAL;
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFDXGIBuffer, IMFDXGIDeviceManager, IMFSample, IMFVideoSampleAllocatorEx, MF_MT_FRAME_SIZE,
    MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_SA_D3D11_BINDFLAGS, MFCreateAttributes, MFCreateDXGIDeviceManager,
    MFCreateMediaType, MFCreateVideoSampleAllocatorEx, MFMediaType_Video, MFVideoFormat_NV12,
};
use windows::core::{Interface, Result};

/// A Media Foundation object handed between our threads.
pub struct Shared<T>(pub T);
// SAFETY: samples, sink writers and the device manager are free-threaded Media Foundation objects, the threads that
// use them are in the multithreaded apartment, and the device is set to multithread-protected before any exist.
unsafe impl<T> Send for Shared<T> {}

/// Lets Media Foundation use the capture's own device, so pictures never leave the GPU.
pub fn device_manager(device: &ID3D11Device) -> Result<IMFDXGIDeviceManager> {
    unsafe {
        // Two threads use the device from here on: the capture's and the encoder's.
        let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        let mut token = 0;
        let mut manager = None;
        MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        let manager = manager.ok_or_else(windows::core::Error::empty)?;
        manager.ResetDevice(device, token)?;
        Ok(manager)
    }
}

/// Copies pictures of one window size into recycled textures of one file size.
pub struct Copier {
    from: (u32, u32),
    to: (u32, u32),
    pool: IMFVideoSampleAllocatorEx,
    device: ID3D11VideoDevice,
    context: ID3D11VideoContext,
    shapes: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
}

impl Copier {
    pub fn new(
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        manager: &IMFDXGIDeviceManager,
        from: (u32, u32),
        to: (u32, u32),
        fps: u32,
    ) -> Result<Self> {
        unsafe {
            let kind = MFCreateMediaType()?;
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
            kind.SetUINT64(&MF_MT_FRAME_SIZE, (to.0 as u64) << 32 | to.1 as u64)?;
            let mut attributes: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attributes, 1)?;
            let attributes = attributes.ok_or_else(windows::core::Error::empty)?;
            attributes.SetUINT32(
                &MF_SA_D3D11_BINDFLAGS,
                (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            )?;
            let mut raw = std::ptr::null_mut();
            MFCreateVideoSampleAllocatorEx(&IMFVideoSampleAllocatorEx::IID, &mut raw)?;
            let pool = IMFVideoSampleAllocatorEx::from_raw(raw);
            pool.SetDirectXManager(manager)?;
            pool.InitializeSampleAllocatorEx(2, clips::pool_size(to.0, to.1, fps), &attributes, &kind)?;

            let device: ID3D11VideoDevice = device.cast()?;
            let context: ID3D11VideoContext = context.cast()?;
            let rate = DXGI_RATIONAL { Numerator: fps, Denominator: 1 };
            let shapes = device.CreateVideoProcessorEnumerator(&D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: rate,
                InputWidth: from.0,
                InputHeight: from.1,
                OutputFrameRate: rate,
                OutputWidth: to.0,
                OutputHeight: to.1,
                Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
            })?;
            let processor = device.CreateVideoProcessor(&shapes, 0)?;
            // No driver "enhancements" (sharpening, noise reduction): the file shows what the game drew.
            context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            context.VideoProcessorSetStreamFrameFormat(&processor, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            // In: full-range RGB (all bits zero). Out: BT.709 (bit 2), nominal range 16-235 (bits 4-5 = 1).
            context.VideoProcessorSetStreamColorSpace(&processor, 0, &D3D11_VIDEO_PROCESSOR_COLOR_SPACE::default());
            context.VideoProcessorSetOutputColorSpace(
                &processor,
                &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 1 << 2 | 1 << 4 },
            );
            // Black bars. In NV12, black's colour channels are in the middle of their range.
            let black = D3D11_VIDEO_COLOR {
                Anonymous: D3D11_VIDEO_COLOR_0 {
                    YCbCr: D3D11_VIDEO_COLOR_YCbCrA { Y: 16.0 / 255.0, Cb: 0.5, Cr: 0.5, A: 1.0 },
                },
            };
            context.VideoProcessorSetOutputBackgroundColor(&processor, true, &black);
            // A window may be an odd number of pixels across; a file can't be. The last row or column is left out.
            let source =
                RECT { left: 0, top: 0, right: clips::even(from.0) as i32, bottom: clips::even(from.1) as i32 };
            context.VideoProcessorSetStreamSourceRect(&processor, 0, true, Some(&source));
            let (left, top, right, bottom) = clips::fit((clips::even(from.0), clips::even(from.1)), to);
            context.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&RECT { left, top, right, bottom }));
            Ok(Self { from, to, pool, device, context, shapes, processor })
        }
    }

    pub fn fits(&self, from: (u32, u32), to: (u32, u32)) -> bool {
        self.from == from && self.to == to
    }

    /// An unused texture, or `None` while the encoder still has all of them.
    pub fn free(&self) -> Option<IMFSample> {
        unsafe { self.pool.AllocateSample() }.ok()
    }

    /// Copies the picture in `from` into `sample`. Queued on the GPU in order, so it reads `from` before Windows
    /// draws the next picture into it.
    pub fn copy(&self, from: &ID3D11Texture2D, sample: &IMFSample) -> Result<()> {
        unsafe {
            let buffer = sample.GetBufferByIndex(0)?;
            // A texture's buffer says it's empty until told otherwise, and the writer refuses empty samples.
            buffer.SetCurrentLength(buffer.GetMaxLength()?)?;
            let buffer: IMFDXGIBuffer = buffer.cast()?;
            let mut raw = std::ptr::null_mut();
            buffer.GetResource(&ID3D11Texture2D::IID, &mut raw)?;
            let to = ID3D11Texture2D::from_raw(raw);

            let mut input = None;
            self.device.CreateVideoProcessorInputView(
                from,
                &self.shapes,
                &D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                    FourCC: 0,
                    ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPIV::default() },
                },
                Some(&mut input),
            )?;
            let mut output = None;
            self.device.CreateVideoProcessorOutputView(
                &to,
                &self.shapes,
                &D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPOV::default() },
                },
                Some(&mut output),
            )?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(input),
                ..Default::default()
            };
            let done =
                self.context.VideoProcessorBlt(&self.processor, output.as_ref(), 0, std::slice::from_ref(&stream));
            ManuallyDrop::drop(&mut stream.pInputSurface);
            done
        }
    }
}

//! One MP4 being written: H.264 from the GPU's encoder and AAC sound, through Media Foundation's sink writer.

use std::collections::VecDeque;
use std::path::Path;

use frameculprit_core::clips::{self, ClipQuality, TICKS_PER_S};
use windows::Win32::Media::MediaFoundation::{
    CODECAPI_AVEncCommonMaxBitRate, CODECAPI_AVEncCommonRateControlMode, CODECAPI_AVEncMPVDefaultBPictureCount,
    CODECAPI_AVEncMPVGOPSize, IMFAttributes, IMFDXGIDeviceManager, IMFSample, IMFSinkWriter, IMFSinkWriterEx,
    IMFTransform, MF_MT_AAC_PAYLOAD_TYPE, MF_MT_ALL_SAMPLES_INDEPENDENT, MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
    MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND,
    MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_MPEG2_PROFILE,
    MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_MT_TRANSFER_FUNCTION, MF_MT_VIDEO_NOMINAL_RANGE, MF_MT_VIDEO_PRIMARIES,
    MF_MT_YUV_MATRIX, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SINK_WRITER_D3D_MANAGER,
    MF_SINK_WRITER_DISABLE_THROTTLING, MF_SINK_WRITER_STATISTICS, MFAudioFormat_AAC, MFAudioFormat_PCM,
    MFCreateAttributes, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample, MFCreateSinkWriterFromURL,
    MFMediaType_Audio, MFMediaType_Video, MFNominalRange_16_235, MFT_FRIENDLY_NAME_Attribute, MFVideoFormat_H264,
    MFVideoFormat_NV12, MFVideoInterlace_Progressive, MFVideoPrimaries_BT709, MFVideoTransFunc_709,
    MFVideoTransferMatrix_BT709, eAVEncCommonRateControlMode_PeakConstrainedVBR, eAVEncH264VProfile_High,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::core::{GUID, HSTRING, Interface, PWSTR, Result};

use super::audio;

/// AAC at 192 kbit/s.
const AAC_BYTES_PER_S: u32 = 24_000;

pub struct VideoFile {
    writer: IMFSinkWriter,
    video: u32,
    audio: Option<u32>,
    fps: u32,
    /// Pictures the encoder hasn't finished, with their times. Holding them keeps their textures from being used
    /// for other pictures. (Hanging them on the samples doesn't work: the encoder copies a sample's attributes to
    /// its output, which the MP4 writer keeps for a second at a time, and every texture is soon taken.)
    in_use: VecDeque<(i64, IMFSample)>,
    /// Sample frames of sound written so far.
    audio_frames: u64,
}

fn attributes(n: u32) -> Result<IMFAttributes> {
    let mut a = None;
    unsafe { MFCreateAttributes(&mut a, n)? };
    a.ok_or_else(windows::core::Error::empty)
}

fn pair(a: u32, b: u32) -> u64 {
    (a as u64) << 32 | b as u64
}

impl VideoFile {
    /// Creates the file and starts its encoder. Takes up to half a second, so not for the capture thread.
    pub fn create(
        path: &Path,
        manager: &IMFDXGIDeviceManager,
        size: (u32, u32),
        fps: u32,
        quality: ClipQuality,
        with_audio: bool,
    ) -> Result<Self> {
        unsafe {
            let options = attributes(3)?;
            options.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
            // The writer would otherwise hold up the thread that writes; the picture pool already limits the queue.
            options.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            options.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, manager)?;
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, &options)?;

            let bitrate = clips::bitrate(size.0, size.1, fps, quality);
            let common = |subtype: &GUID| -> Result<_> {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
                t.SetUINT64(&MF_MT_FRAME_SIZE, pair(size.0, size.1))?;
                t.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1))?;
                t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
                t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                // Without these, players guess which colours the numbers mean, and some guess wrong.
                t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
                t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
                t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
                t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
                Ok(t)
            };
            let out = common(&MFVideoFormat_H264)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
            out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            let video = writer.AddStream(&out)?;
            let input = common(&MFVideoFormat_NV12)?;
            // A keyframe a second, so seeking and cutting are quick. No B-frames: replay joins files as they are.
            let tune = attributes(5)?;
            tune.SetUINT32(
                &CODECAPI_AVEncCommonRateControlMode,
                eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32,
            )?;
            tune.SetUINT32(&CODECAPI_AVEncCommonMaxBitRate, bitrate / 2 * 3)?;
            tune.SetUINT32(&CODECAPI_AVEncMPVGOPSize, fps)?;
            tune.SetUINT32(&CODECAPI_AVEncMPVDefaultBPictureCount, 0)?;
            if let Err(e) = writer.SetInputMediaType(video, &input, &tune) {
                log::debug!("the encoder took no tuning ({e}); using its defaults");
                writer.SetInputMediaType(video, &input, None)?;
            }

            let audio = if with_audio { Some(add_audio(&writer)?) } else { None };
            writer.BeginWriting()?;
            log::debug!("{} opened, encoder {}", path.display(), encoder_name(&writer, video));
            Ok(Self { writer, video, audio, fps, in_use: VecDeque::new(), audio_frames: 0 })
        }
    }

    /// Shows `picture` in slot `n` of this file (its first slot is 0). The same picture may fill several slots.
    pub fn picture(&mut self, picture: &IMFSample, n: i64) -> Result<()> {
        unsafe {
            let sample = MFCreateSample()?;
            sample.AddBuffer(&picture.GetBufferByIndex(0)?)?;
            let from = clips::slot_ticks(n, self.fps);
            sample.SetSampleTime(from)?;
            sample.SetSampleDuration(clips::slot_ticks(n + 1, self.fps) - from)?;
            self.in_use.push_back((from, picture.clone()));
            self.writer.WriteSample(self.video, &sample)
        }
    }

    /// Lets go of the pictures the encoder is done with.
    pub fn release(&mut self) {
        let mut stats =
            MF_SINK_WRITER_STATISTICS { cb: size_of::<MF_SINK_WRITER_STATISTICS>() as u32, ..Default::default() };
        if unsafe { self.writer.GetStatistics(self.video, &mut stats) }.is_err() || stats.qwNumSamplesEncoded == 0 {
            return;
        }
        while self.in_use.front().is_some_and(|(at, _)| *at <= stats.llLastTimestampEncoded) {
            self.in_use.pop_front();
        }
    }

    /// Appends sound (16-bit stereo at 48 kHz).
    pub fn sound(&mut self, pcm: &[u8]) -> Result<()> {
        let Some(stream) = self.audio else { return Ok(()) };
        if pcm.is_empty() {
            return Ok(());
        }
        unsafe {
            let buffer = MFCreateMemoryBuffer(pcm.len() as u32)?;
            let mut to = std::ptr::null_mut();
            buffer.Lock(&mut to, None, None)?;
            std::ptr::copy_nonoverlapping(pcm.as_ptr(), to, pcm.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(pcm.len() as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            let ticks = |frames: u64| (frames as i128 * TICKS_PER_S as i128 / audio::SAMPLE_RATE as i128) as i64;
            let from = ticks(self.audio_frames);
            self.audio_frames += (pcm.len() / audio::BLOCK_ALIGN) as u64;
            sample.SetSampleTime(from)?;
            sample.SetSampleDuration(ticks(self.audio_frames) - from)?;
            self.writer.WriteSample(stream, &sample)
        }
    }

    /// Encodes what is left and completes the file. Blocks until that's done.
    pub fn finish(self) -> Result<()> {
        unsafe { self.writer.Finalize() }
    }
}

unsafe fn add_audio(writer: &IMFSinkWriter) -> Result<u32> {
    unsafe {
        let base = |subtype: &GUID| -> Result<_> {
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
            t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, audio::SAMPLE_RATE)?;
            t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, audio::CHANNELS as u32)?;
            Ok(t)
        };
        let out = base(&MFAudioFormat_AAC)?;
        out.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, AAC_BYTES_PER_S)?;
        out.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
        let stream = writer.AddStream(&out)?;
        let input = base(&MFAudioFormat_PCM)?;
        input.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, audio::BLOCK_ALIGN as u32)?;
        input.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, audio::SAMPLE_RATE * audio::BLOCK_ALIGN as u32)?;
        input.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
        writer.SetInputMediaType(stream, &input, None)?;
        Ok(stream)
    }
}

/// "NVIDIA H.264 Encoder MFT", for the log.
fn encoder_name(writer: &IMFSinkWriter, stream: u32) -> String {
    let name = || -> Result<String> {
        unsafe {
            let writer: IMFSinkWriterEx = writer.cast()?;
            let mut encoder: Option<IMFTransform> = None;
            writer.GetTransformForStream(stream, 0, None, &mut encoder)?;
            let attributes = encoder.ok_or_else(windows::core::Error::empty)?.GetAttributes()?;
            let mut text = PWSTR::null();
            let mut len = 0;
            attributes.GetAllocatedString(&MFT_FRIENDLY_NAME_Attribute, &mut text, &mut len)?;
            let name = text.to_string().unwrap_or_default();
            CoTaskMemFree(Some(text.0 as *const _));
            Ok(name)
        }
    };
    name().unwrap_or_else(|_| "unnamed".into())
}

//! Joins replay segments into one MP4 without re-encoding: Media Foundation reads each segment's compressed
//! samples (video and audio interleaved, as stored) and writes them, with shifted timestamps, through a sink writer
//! whose input and output types match, so nothing is decoded or encoded.

use windows::Win32::Media::MediaFoundation::{
    IMFSinkWriter, IMFSourceReader, MF_MT_MAJOR_TYPE, MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_ANY_STREAM,
    MF_SOURCE_READER_FIRST_AUDIO_STREAM, MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_ENDOFSTREAM,
    MF_VERSION, MFCreateSinkWriterFromURL, MFCreateSourceReaderFromURL, MFMediaType_Video, MFSTARTUP_FULL, MFStartup,
};
use windows::core::HSTRING;

/// 100-ns units.
type Ticks = i64;

/// Media Foundation is started once and left running: the files being recorded use the same platform, and shutting
/// it down after a save would stall them.
pub fn start_media_foundation() -> Result<(), String> {
    static STARTED: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    STARTED.get_or_init(|| unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.map_err(|e| e.to_string())).clone()
}

/// Writes `parts` (oldest first) into `out` as one file. All parts must come from encoders with the same settings.
pub fn join(parts: &[String], out: &str) -> Result<(), String> {
    if parts.is_empty() {
        return Err("Nothing has been recorded yet.".into());
    }
    start_media_foundation()?;
    unsafe { join_inner(parts, out).map_err(|e| format!("Couldn't write the clip ({e}).")) }
}

/// Opens a part with only its first video and audio streams selected, in their stored (compressed) formats.
/// Returns how many streams are selected.
unsafe fn open(path: &str) -> windows::core::Result<(IMFSourceReader, u32)> {
    unsafe {
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), None)?;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        let mut selected = 0;
        for s in [MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32] {
            if let Ok(native) = reader.GetNativeMediaType(s, 0) {
                reader.SetStreamSelection(s, true)?;
                reader.SetCurrentMediaType(s, None, &native)?;
                selected += 1;
            }
        }
        Ok((reader, selected))
    }
}

unsafe fn join_inner(parts: &[String], out: &str) -> windows::core::Result<()> {
    unsafe {
        let writer: IMFSinkWriter = MFCreateSinkWriterFromURL(&HSTRING::from(out), None, None)?;
        // Writer streams take their types from the first part: (is video, writer index).
        let (first, _) = open(&parts[0])?;
        let mut video_out = None;
        let mut audio_out = None;
        for (s, slot) in [
            (MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, &mut video_out),
            (MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32, &mut audio_out),
        ] {
            if let Ok(t) = first.GetCurrentMediaType(s) {
                let index = writer.AddStream(&t)?;
                writer.SetInputMediaType(index, &t, None)?;
                *slot = Some(index);
            }
        }
        drop(first);
        writer.BeginWriting()?;

        let mut offset: Ticks = 0;
        for part in parts {
            let (reader, selected) = open(part)?;
            let mut ended = 0;
            let mut part_end: Ticks = 0;
            while ended < selected {
                let mut stream = 0u32;
                let mut flags = 0u32;
                let mut ts: Ticks = 0;
                let mut sample = None;
                reader.ReadSample(
                    MF_SOURCE_READER_ANY_STREAM.0 as u32,
                    0,
                    Some(&mut stream),
                    Some(&mut flags),
                    Some(&mut ts),
                    Some(&mut sample),
                )?;
                // Each selected stream reports its end once; the other may still have samples.
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    ended += 1;
                }
                let Some(sample) = sample else { continue };
                let is_video = reader
                    .GetCurrentMediaType(stream)
                    .and_then(|t| t.GetGUID(&MF_MT_MAJOR_TYPE))
                    .is_ok_and(|g| g == MFMediaType_Video);
                let Some(index) = (if is_video { video_out } else { audio_out }) else { continue };
                let duration = sample.GetSampleDuration().unwrap_or(0);
                sample.SetSampleTime(ts + offset)?;
                writer.WriteSample(index, &sample)?;
                part_end = part_end.max(ts + duration);
            }
            offset += part_end;
        }
        writer.Finalize()
    }
}

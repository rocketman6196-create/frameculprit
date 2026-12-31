//! The recordings and replay clips FrameCulprit saved, as the Recordings list shows them. Files are named
//! `"<game> <time> replay.mp4"` or `"<game> <time> recording.mp4"` (see `csv::file_stem`); nothing else in the
//! folder is listed or touched, since a folder the user picked may hold their own videos too.

use std::io::{Read, Seek, SeekFrom};

use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RecordingKind {
    /// Instant replay: the last seconds, saved with the hotkey or the button.
    Replay,
    Recording,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RecordingFile {
    /// The file name, which is also how the window refers to it.
    pub name: String,
    pub game: String,
    pub kind: RecordingKind,
    /// When it was saved (Unix ms, from the name).
    pub saved_ms: f64,
    /// Length in seconds. `None` while a recording is still being written, or if the file is damaged.
    pub duration_s: Option<f32>,
    // JSON numbers are exact up to 2^53 bytes, far past any file.
    #[ts(type = "number")]
    pub bytes: u64,
}

/// Game, save time (Unix ms) and kind from one of FrameCulprit's file names; `None` for any other file.
pub fn parse_name(file_name: &str) -> Option<(String, f64, RecordingKind)> {
    let stem = file_name.strip_suffix(".mp4").or_else(|| file_name.strip_suffix(".MP4"))?;
    let (rest, kind) = stem.rsplit_once(' ')?;
    let kind = match kind {
        "replay" => RecordingKind::Replay,
        "recording" => RecordingKind::Recording,
        _ => return None,
    };
    let (game, stamp) = rest.rsplit_once(' ')?;
    let ms = stamp_ms(stamp)?;
    if game.is_empty() {
        return None;
    }
    Some((game.to_owned(), ms, kind))
}

/// Whether a name the window sent is safe to join to the recordings folder: one of FrameCulprit's own file names,
/// with nothing that could point outside the folder.
pub fn is_own_file_name(name: &str) -> bool {
    !name.chars().any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
        && !name.starts_with('.')
        && parse_name(name).is_some()
}

/// `2026-12-09T05-57-04Z` (see `diagnostics::file_timestamp`) to Unix ms.
fn stamp_ms(stamp: &str) -> Option<f64> {
    let b = stamp.as_bytes();
    if b.len() != 20 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b'-' || b[16] != b'-' || b[19] != b'Z'
    {
        return None;
    }
    let num = |from: usize, to: usize| stamp.get(from..to)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (h, mi, s) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 60 {
        return None;
    }
    let days = days_from_civil(y, mo as u32, d as u32);
    Some(((days * 86_400 + h * 3600 + mi * 60 + s) * 1000) as f64)
}

/// Days since 1970-01-01 for a calendar date (Howard Hinnant's algorithm, the inverse of the one in diagnostics).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The length of an MP4 from its movie header (`moov` → `mvhd`), reading only box headers: the video data is
/// skipped, wherever the header sits. `None` when there is no complete header yet (a recording still being written)
/// or the file isn't an MP4.
pub fn mp4_duration_s<R: Read + Seek>(r: &mut R) -> Option<f64> {
    let end = r.seek(SeekFrom::End(0)).ok()?;
    let mut at = 0u64;
    while at + 8 <= end {
        let (size, kind, header) = box_header(r, at, end)?;
        if &kind == b"moov" {
            return mvhd_in(r, at + header, at + size);
        }
        at += size;
    }
    None
}

fn mvhd_in<R: Read + Seek>(r: &mut R, mut at: u64, end: u64) -> Option<f64> {
    while at + 8 <= end {
        let (size, kind, header) = box_header(r, at, end)?;
        if &kind == b"mvhd" {
            r.seek(SeekFrom::Start(at + header)).ok()?;
            let mut version = [0u8; 4];
            r.read_exact(&mut version).ok()?;
            let (timescale, duration) = if version[0] == 1 {
                let mut b = [0u8; 28];
                r.read_exact(&mut b).ok()?;
                (u32::from_be_bytes(b[16..20].try_into().ok()?), u64::from_be_bytes(b[20..28].try_into().ok()?))
            } else {
                let mut b = [0u8; 16];
                r.read_exact(&mut b).ok()?;
                (u32::from_be_bytes(b[8..12].try_into().ok()?), u32::from_be_bytes(b[12..16].try_into().ok()?) as u64)
            };
            return (timescale > 0).then_some(duration as f64 / timescale as f64);
        }
        at += size;
    }
    None
}

/// Size (header included), type and header length of the box at `at`. A box that runs past `end` (or has a size
/// too small to be one) means the file is cut short.
fn box_header<R: Read + Seek>(r: &mut R, at: u64, end: u64) -> Option<(u64, [u8; 4], u64)> {
    r.seek(SeekFrom::Start(at)).ok()?;
    let mut h = [0u8; 8];
    r.read_exact(&mut h).ok()?;
    let kind: [u8; 4] = h[4..8].try_into().ok()?;
    let (size, header) = match u32::from_be_bytes(h[0..4].try_into().ok()?) {
        // To the end of the file.
        0 => (end - at, 8),
        // A 64-bit size follows.
        1 => {
            let mut big = [0u8; 8];
            r.read_exact(&mut big).ok()?;
            (u64::from_be_bytes(big), 16)
        }
        n => (n as u64, 8),
    };
    (size >= header && at + size <= end).then_some((size, kind, header))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn reads_frameculprit_names_and_nothing_else() {
        let (game, ms, kind) = parse_name("Counter-Strike 2 2026-12-09T05-57-04Z recording.mp4").unwrap();
        assert_eq!((game.as_str(), kind), ("Counter-Strike 2", RecordingKind::Recording));
        // 2026-12-09 05:57:04 UTC.
        assert_eq!(ms, 1_796_795_824_000.0);
        assert_eq!(parse_name("Game 2026-01-01T00-00-00Z replay.mp4").unwrap().2, RecordingKind::Replay);
        for other in [
            "holiday.mp4",
            "Game 2026-12-09T05-57-04Z recording.mkv",
            "Game 2026-12-09T05-57-04Z clip.mp4",
            "Game 2026-13-09T05-57-04Z replay.mp4",
            "Game yesterday replay.mp4",
            " 2026-12-09T05-57-04Z replay.mp4",
            "segment-000007.mp4",
        ] {
            assert_eq!(parse_name(other), None, "{other}");
        }
    }

    #[test]
    fn stamps_round_trip_with_the_file_timestamp() {
        for s in [0u64, 951_782_400, 1_796_795_824, 4_102_444_799] {
            let stamp = crate::diagnostics::file_timestamp(s);
            assert_eq!(stamp_ms(&stamp), Some(s as f64 * 1000.0), "{stamp}");
        }
    }

    #[test]
    fn only_own_names_can_be_used_as_paths() {
        assert!(is_own_file_name("Game 2026-12-09T05-57-04Z replay.mp4"));
        for bad in [
            r"..\Game 2026-12-09T05-57-04Z replay.mp4",
            "../Game 2026-12-09T05-57-04Z replay.mp4",
            r"C:\Windows\Game 2026-12-09T05-57-04Z replay.mp4",
            "C:Game 2026-12-09T05-57-04Z replay.mp4",
            "notes.txt",
        ] {
            assert!(!is_own_file_name(bad), "{bad}");
        }
    }

    fn mp4_box(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut b = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        b.extend_from_slice(kind);
        b.extend_from_slice(body);
        b
    }

    fn mvhd_v0(timescale: u32, duration: u32) -> Vec<u8> {
        let mut body = vec![0u8; 4 + 8];
        body.extend_from_slice(&timescale.to_be_bytes());
        body.extend_from_slice(&duration.to_be_bytes());
        body.extend_from_slice(&[0u8; 80]);
        mp4_box(b"mvhd", &body)
    }

    #[test]
    fn finds_the_length_after_the_video_data() {
        // Media Foundation writes the header last: ftyp, mdat, moov.
        let mut file = mp4_box(b"ftyp", b"isom\0\0\0\0");
        file.extend(mp4_box(b"mdat", &vec![7u8; 5000]));
        let mut moov = mp4_box(b"udta", &[0u8; 10]);
        moov.extend(mvhd_v0(1000, 7233));
        file.extend(mp4_box(b"moov", &moov));
        let d = mp4_duration_s(&mut Cursor::new(file)).unwrap();
        assert!((d - 7.233).abs() < 1e-9, "{d}");
    }

    #[test]
    fn reads_version_1_headers_and_64_bit_box_sizes() {
        let mut body = vec![1u8, 0, 0, 0];
        body.extend_from_slice(&[0u8; 16]);
        body.extend_from_slice(&90_000u32.to_be_bytes());
        body.extend_from_slice(&(90_000u64 * 3600).to_be_bytes());
        let moov = mp4_box(b"moov", &mp4_box(b"mvhd", &body));
        // An mdat with a 64-bit size: 1, "mdat", then the size.
        let mut file = 1u32.to_be_bytes().to_vec();
        file.extend_from_slice(b"mdat");
        file.extend_from_slice(&(16u64 + 100).to_be_bytes());
        file.extend_from_slice(&[0u8; 100]);
        file.extend(moov);
        assert_eq!(mp4_duration_s(&mut Cursor::new(file)), Some(3600.0));
    }

    #[test]
    fn a_file_still_being_written_has_no_length_yet() {
        let mut file = mp4_box(b"ftyp", b"isom\0\0\0\0");
        // mdat claims more data than has been written so far, and there is no moov yet.
        file.extend_from_slice(&100_000u32.to_be_bytes());
        file.extend_from_slice(b"mdat");
        file.extend_from_slice(&[0u8; 500]);
        assert_eq!(mp4_duration_s(&mut Cursor::new(file)), None);
        assert_eq!(mp4_duration_s(&mut Cursor::new(Vec::new())), None);
        assert_eq!(mp4_duration_s(&mut Cursor::new(b"not a video at all".to_vec())), None);
    }
}

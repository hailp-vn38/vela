//! Minimal ISO BMFF / MP4 helpers: box lookup, duration probe and the built-in synthetic encoder.

/// Prefix of the `mdat` payload written by [`encode_minimal_mp4`].
const SYNTHETIC_STREAM_PREFIX: &str = "MP4_STREAM|";

/// Returns the `mdat` payload when `bytes` is a container from [`encode_minimal_mp4`]
/// (the built-in `builtin_mp4_renderer`), `None` for real MP4 files.
pub(crate) fn synthetic_mp4_stream(bytes: &[u8]) -> Option<&str> {
    find_iso_bmff_box(bytes, b"mdat")
        .and_then(|mdat| std::str::from_utf8(mdat).ok())
        .filter(|s| s.starts_with(SYNTHETIC_STREAM_PREFIX))
}

pub(crate) fn find_iso_bmff_box<'a>(mut data: &'a [u8], target: &[u8; 4]) -> Option<&'a [u8]> {
    while data.len() >= 8 {
        let size32 = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize;
        let kind = &data[4..8];
        let (box_len, header_len) = if size32 == 1 {
            if data.len() < 16 {
                return None;
            }
            let size64 = u64::from_be_bytes(data[8..16].try_into().ok()?) as usize;
            (size64, 16usize)
        } else if size32 == 0 {
            (data.len(), 8usize)
        } else {
            (size32, 8usize)
        };
        if box_len < header_len || box_len > data.len() {
            return None;
        }
        if kind == target {
            return Some(&data[header_len..box_len]);
        }
        data = &data[box_len..];
    }
    None
}

/// Đọc thời lượng thực tế (giây) từ container ISO BMFF / MP4 (`moov -> mvhd`, version 0 hoặc version 1),
/// kèm nhánh fallback đọc `mdat` (`dur=Ns`) cho các synthetic stream cũ.
pub fn inspect_mp4_duration_secs(bytes: &[u8]) -> Option<u32> {
    if let Some(moov) = find_iso_bmff_box(bytes, b"moov") {
        if let Some(mvhd) = find_iso_bmff_box(moov, b"mvhd") {
            if !mvhd.is_empty() {
                let version = mvhd[0];
                let (timescale, duration) = if version == 1 && mvhd.len() >= 28 {
                    let ts = u32::from_be_bytes(mvhd[16..20].try_into().ok()?) as u64;
                    let dur = u64::from_be_bytes(mvhd[20..28].try_into().ok()?);
                    (ts, dur)
                } else if version == 0 && mvhd.len() >= 20 {
                    let ts = u32::from_be_bytes(mvhd[12..16].try_into().ok()?) as u64;
                    let dur = u32::from_be_bytes(mvhd[16..20].try_into().ok()?) as u64;
                    (ts, dur)
                } else {
                    (0, 0)
                };
                if let Some(secs) = duration
                    .saturating_add(timescale / 2)
                    .checked_div(timescale)
                {
                    return Some(secs.max(1) as u32);
                }
            }
        }
    }

    if let Some(mdat) = find_iso_bmff_box(bytes, b"mdat") {
        if let Ok(text) = std::str::from_utf8(mdat) {
            if let Some(pos) = text.find("dur=") {
                let rest = &text[pos + "dur=".len()..];
                let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(secs) = digits.parse::<u32>() {
                    if secs > 0 {
                        return Some(secs);
                    }
                }
            }
        }
    }
    None
}

/// Tạo container ISO BMFF / MP4 (`ftyp` + `moov/mvhd` + `mdat`) hợp lệ chứa metadata đặc tả cảnh video.
pub(crate) fn encode_minimal_mp4(
    prompt: &str,
    width: u32,
    height: u32,
    duration_secs: u32,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(256 + prompt.len());
    // Box 1: `ftyp` (24 bytes) - ISO Base Media File Format (`isom`, `mp42`)
    let ftyp_len: u32 = 24;
    out.extend_from_slice(&ftyp_len.to_be_bytes());
    out.extend_from_slice(b"ftyp");
    out.extend_from_slice(b"isom");
    out.extend_from_slice(&512u32.to_be_bytes());
    out.extend_from_slice(b"isommp42");

    // Box 2: `moov` (116 bytes) chứa `mvhd` (108 bytes, version 0, timescale = 1000)
    let mut mvhd_payload = [0u8; 100];
    let timescale: u32 = 1000;
    let duration_ms: u32 = duration_secs.max(1).saturating_mul(timescale);
    mvhd_payload[12..16].copy_from_slice(&timescale.to_be_bytes());
    mvhd_payload[16..20].copy_from_slice(&duration_ms.to_be_bytes());
    mvhd_payload[20..24].copy_from_slice(&0x0001_0000u32.to_be_bytes()); // rate = 1.0
    mvhd_payload[24..26].copy_from_slice(&0x0100u16.to_be_bytes()); // volume = 1.0
    mvhd_payload[96..100].copy_from_slice(&1u32.to_be_bytes()); // next_track_id = 1

    let mvhd_len: u32 = 8 + (mvhd_payload.len() as u32);
    let moov_len: u32 = 8 + mvhd_len;
    out.extend_from_slice(&moov_len.to_be_bytes());
    out.extend_from_slice(b"moov");
    out.extend_from_slice(&mvhd_len.to_be_bytes());
    out.extend_from_slice(b"mvhd");
    out.extend_from_slice(&mvhd_payload);

    // Box 3: `mdat` chứa thông tin khung hình và prompt
    let payload = format!(
        "{SYNTHETIC_STREAM_PREFIX}w={width}|h={height}|dur={duration_secs}s|prompt={prompt}"
    );
    let mdat_len = (8 + payload.len()) as u32;
    out.extend_from_slice(&mdat_len.to_be_bytes());
    out.extend_from_slice(b"mdat");
    out.extend_from_slice(payload.as_bytes());
    out
}

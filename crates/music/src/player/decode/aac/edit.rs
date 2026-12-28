use std::io::{self, Read, Seek, SeekFrom};

#[derive(Clone, Copy)]
pub(super) struct Edit {
    pub(super) media_time: i64,
    pub(super) duration: u64,
    pub(super) movie_scale: u32,
    pub(super) track_scale: u32,
}

#[derive(Clone, Copy)]
struct Atom {
    kind: [u8; 4],
    payload: u64,
    end: u64,
}

pub(super) fn mp4_edit<R: Read + Seek>(reader: &mut R) -> io::Result<Option<Edit>> {
    let file_end = reader.seek(SeekFrom::End(0))?;
    let Some(moov) = child(reader, 0, file_end, *b"moov")? else {
        return Ok(None);
    };
    let Some(movie_header) = child(reader, moov.payload, moov.end, *b"mvhd")? else {
        return Ok(None);
    };
    reader.seek(SeekFrom::Start(movie_header.payload))?;
    let version = read_u8(reader)?;
    reader.seek(SeekFrom::Current(3))?;
    reader.seek(SeekFrom::Current(if version == 1 { 16 } else { 8 }))?;
    let movie_scale = read_u32(reader)?;
    if movie_scale == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid MP4 movie time scale",
        ));
    }
    let mut position = moov.payload;
    while let Some(track) = next_atom(reader, &mut position, moov.end)? {
        if track.kind != *b"trak" {
            continue;
        }
        let Some(media) = child(reader, track.payload, track.end, *b"mdia")? else {
            continue;
        };
        if !is_audio_track(reader, media)? {
            continue;
        }
        let track_scale = media_time_scale(reader, media)?;
        if track_scale == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid MP4 track time scale",
            ));
        }
        let Some(edits) = child(reader, track.payload, track.end, *b"edts")? else {
            return Ok(None);
        };
        let Some(list) = child(reader, edits.payload, edits.end, *b"elst")? else {
            return Ok(None);
        };
        let (media_time, duration) = read_edit_list(reader, list)?;
        return Ok(media_time.map(|media_time| Edit {
            media_time,
            duration,
            movie_scale,
            track_scale,
        }));
    }
    Ok(None)
}

fn read_edit_list<R: Read + Seek>(reader: &mut R, atom: Atom) -> io::Result<(Option<i64>, u64)> {
    reader.seek(SeekFrom::Start(atom.payload))?;
    let version = read_u8(reader)?;
    reader.seek(SeekFrom::Current(3))?;
    let count = read_u32(reader)?;
    let mut start = None;
    let mut duration = 0u64;
    for _ in 0..count {
        let (segment_duration, media_time) = if version == 1 {
            (read_u64(reader)?, read_i64(reader)?)
        } else {
            (u64::from(read_u32(reader)?), i64::from(read_i32(reader)?))
        };
        let rate_integer = read_i16(reader)?;
        let rate_fraction = read_i16(reader)?;
        if media_time >= 0 && rate_integer == 1 && rate_fraction == 0 {
            start.get_or_insert(media_time);
            duration = duration.saturating_add(segment_duration);
        }
    }
    Ok((start, duration))
}

fn media_time_scale<R: Read + Seek>(reader: &mut R, media: Atom) -> io::Result<u32> {
    let Some(header) = child(reader, media.payload, media.end, *b"mdhd")? else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "missing MP4 media header",
        ));
    };
    reader.seek(SeekFrom::Start(header.payload))?;
    let version = read_u8(reader)?;
    reader.seek(SeekFrom::Current(3 + if version == 1 { 16 } else { 8 }))?;
    read_u32(reader)
}

fn is_audio_track<R: Read + Seek>(reader: &mut R, media: Atom) -> io::Result<bool> {
    let Some(handler) = child(reader, media.payload, media.end, *b"hdlr")? else {
        return Ok(false);
    };
    reader.seek(SeekFrom::Start(handler.payload + 8))?;
    let mut kind = [0; 4];
    reader.read_exact(&mut kind)?;
    Ok(kind == *b"soun")
}

fn child<R: Read + Seek>(
    reader: &mut R,
    start: u64,
    end: u64,
    kind: [u8; 4],
) -> io::Result<Option<Atom>> {
    let mut position = start;
    while let Some(atom) = next_atom(reader, &mut position, end)? {
        if atom.kind == kind {
            return Ok(Some(atom));
        }
    }
    Ok(None)
}

fn next_atom<R: Read + Seek>(
    reader: &mut R,
    position: &mut u64,
    end: u64,
) -> io::Result<Option<Atom>> {
    if *position + 8 > end {
        return Ok(None);
    }
    reader.seek(SeekFrom::Start(*position))?;
    let size32 = read_u32(reader)?;
    let mut kind = [0; 4];
    reader.read_exact(&mut kind)?;
    let (size, header) = if size32 == 1 {
        (read_u64(reader)?, 16)
    } else if size32 == 0 {
        (end - *position, 8)
    } else {
        (u64::from(size32), 8)
    };
    if size < header || (*position).saturating_add(size) > end {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid MP4 atom",
        ));
    }
    let atom = Atom {
        kind,
        payload: *position + header,
        end: *position + size,
    };
    *position += size;
    Ok(Some(atom))
}

pub(super) fn scale(value: u64, rate: u32, time_scale: u32) -> u64 {
    (u128::from(value) * u128::from(rate) / u128::from(time_scale)) as u64
}

fn read_u8<R: Read>(reader: &mut R) -> io::Result<u8> {
    let mut bytes = [0; 1];
    reader.read_exact(&mut bytes)?;
    Ok(bytes[0])
}

fn read_u32<R: Read>(reader: &mut R) -> io::Result<u32> {
    let mut bytes = [0; 4];
    reader.read_exact(&mut bytes)?;
    Ok(u32::from_be_bytes(bytes))
}

fn read_i32<R: Read>(reader: &mut R) -> io::Result<i32> {
    let mut bytes = [0; 4];
    reader.read_exact(&mut bytes)?;
    Ok(i32::from_be_bytes(bytes))
}

fn read_u64<R: Read>(reader: &mut R) -> io::Result<u64> {
    let mut bytes = [0; 8];
    reader.read_exact(&mut bytes)?;
    Ok(u64::from_be_bytes(bytes))
}

fn read_i64<R: Read>(reader: &mut R) -> io::Result<i64> {
    let mut bytes = [0; 8];
    reader.read_exact(&mut bytes)?;
    Ok(i64::from_be_bytes(bytes))
}

fn read_i16<R: Read>(reader: &mut R) -> io::Result<i16> {
    let mut bytes = [0; 2];
    reader.read_exact(&mut bytes)?;
    Ok(i16::from_be_bytes(bytes))
}

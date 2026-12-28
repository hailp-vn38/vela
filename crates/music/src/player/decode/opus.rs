use std::{
    io::{self, Read, Seek, SeekFrom},
    time::Duration,
};

use opus2::{Channels, Decoder};
use symphonia::{
    core::{
        codecs::CODEC_TYPE_OPUS,
        formats::{FormatOptions, FormatReader, SeekMode, SeekTo},
        io::MediaSourceStream,
    },
    default::formats::MkvReader,
};

use super::Decode;

const RATE: u32 = 48_000;
const PREROLL: Duration = Duration::from_millis(80);
const MAX_PACKET_FRAMES: usize = 5_760;

pub(super) struct OpusDecoder {
    format: MkvReader,
    decoder: Decoder,
    track_id: u32,
    time_base: symphonia::core::units::TimeBase,
    channels: usize,
    output: Vec<f32>,
    pending: Vec<f32>,
    skip_frames: usize,
    pre_skip: usize,
    discard_frames: usize,
    finished: bool,
}

impl OpusDecoder {
    pub(super) fn new<R: symphonia::core::io::MediaSource + 'static>(
        mut reader: R,
    ) -> io::Result<Self> {
        let size = reader.seek(SeekFrom::End(0))?;
        let discard_frames = discard_padding(&mut reader, size)?;
        reader.seek(SeekFrom::Start(0))?;
        let source = MediaSourceStream::new(Box::new(reader), Default::default());
        let format = MkvReader::try_new(source, &FormatOptions::default())
            .map_err(|error| io::Error::other(error.to_string()))?;
        let track = format
            .tracks()
            .iter()
            .find(|track| track.codec_params.codec == CODEC_TYPE_OPUS)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "no Opus track"))?;
        let track_id = track.id;
        let params = track.codec_params.clone();
        let extra = params.extra_data.as_deref().unwrap_or_default();
        let channels = params
            .channels
            .map(|channels| channels.count())
            .or_else(|| extra.get(9).map(|channels| usize::from(*channels)))
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing Opus channels"))?;
        let opus_channels = match channels {
            1 => Channels::Mono,
            2 => Channels::Stereo,
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "Opus supports mono or stereo playback",
                ));
            }
        };
        let pre_skip = extra
            .get(10..12)
            .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]) as usize)
            .unwrap_or_default();
        let time_base = params
            .time_base
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing Opus time base"))?;

        Ok(Self {
            format,
            decoder: Decoder::new(RATE, opus_channels)
                .map_err(|error| io::Error::other(error.to_string()))?,
            track_id,
            time_base,
            channels,
            output: Vec::new(),
            pending: Vec::new(),
            skip_frames: pre_skip,
            pre_skip,
            discard_frames,
            finished: false,
        })
    }

    fn decode_packet(&mut self) -> Option<Vec<f32>> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(packet) => packet,
                Err(error) => {
                    super::log_end(&error);
                    return None;
                }
            };
            if packet.track_id() != self.track_id {
                continue;
            }
            let mut samples = vec![0.0; MAX_PACKET_FRAMES * self.channels];
            let frames = match self.decoder.decode_float(packet.buf(), &mut samples, false) {
                Ok(frames) => frames,
                Err(error) => {
                    eprintln!("music: bỏ frame Opus lỗi: {error}");
                    continue;
                }
            };
            samples.truncate(frames * self.channels);
            let skipped = self.skip_frames.min(frames);
            self.skip_frames -= skipped;
            samples.drain(..skipped * self.channels);
            if !samples.is_empty() {
                return Some(samples);
            }
        }
    }

    fn finish(&mut self) -> Option<&[f32]> {
        self.finished = true;
        let trim = self.discard_frames.saturating_mul(self.channels);
        self.pending
            .truncate(self.pending.len().saturating_sub(trim));
        if self.pending.is_empty() {
            return None;
        }
        self.output = std::mem::take(&mut self.pending);
        Some(&self.output)
    }
}

impl Decode for OpusDecoder {
    fn next(&mut self) -> Option<&[f32]> {
        if self.finished {
            return None;
        }
        self.output.clear();
        loop {
            match self.decode_packet() {
                Some(samples) if self.pending.is_empty() => self.pending = samples,
                Some(samples) => {
                    self.output = std::mem::replace(&mut self.pending, samples);
                    return Some(&self.output);
                }
                None => return self.finish(),
            }
        }
    }

    fn seek(&mut self, to: Duration) -> io::Result<()> {
        let target = to.as_secs_f64();
        let seek_to = to.saturating_sub(PREROLL).into();
        let seeked = self
            .format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: seek_to,
                    track_id: Some(self.track_id),
                },
            )
            .map_err(|error| io::Error::other(error.to_string()))?;
        self.decoder
            .reset_state()
            .map_err(|error| io::Error::other(error.to_string()))?;
        self.output.clear();
        self.pending.clear();
        self.finished = false;
        let actual = self.time_base.calc_time(seeked.actual_ts);
        let actual_seconds = actual.seconds as f64 + actual.frac;
        self.skip_frames = ((target - actual_seconds).max(0.0) * RATE as f64).round() as usize;
        if to.is_zero() {
            self.skip_frames = self.pre_skip;
        }
        Ok(())
    }

    fn rate(&self) -> u32 {
        RATE
    }

    fn channels(&self) -> u16 {
        self.channels as u16
    }
}

fn discard_padding<R: Read + Seek>(reader: &mut R, size: u64) -> io::Result<usize> {
    let length = size.min(8 * 1024) as usize;
    reader.seek(SeekFrom::End(-(length as i64)))?;
    let mut tail = vec![0; length];
    reader.read_exact(&mut tail)?;
    let _ = reader.seek(SeekFrom::Start(0))?;

    for index in (0..tail.len().saturating_sub(2)).rev() {
        if tail[index..].starts_with(&[0x75, 0xa2])
            && let Some(nanos) = ebml_signed(&tail[index + 2..])
            && nanos > 0
        {
            return Ok((nanos as u128 * RATE as u128 / 1_000_000_000) as usize);
        }
    }
    Ok(0)
}

fn ebml_signed(bytes: &[u8]) -> Option<i64> {
    let first = *bytes.first()?;
    let mask = first.leading_zeros() as usize;
    if mask == 8 || mask > 7 || bytes.len() <= mask {
        return None;
    }
    let size = (first & (0xff >> (mask + 1))) as usize;
    let size = size + mask;
    if size == 0 || size > 8 || bytes.len() < size + 1 {
        return None;
    }
    let payload = &bytes[1..=size];
    let value = payload
        .iter()
        .fold(0i64, |value, byte| (value << 8) | i64::from(*byte));
    let sign_bits = (8 - size) * 8;
    Some((value << sign_bits) >> sign_bits)
}

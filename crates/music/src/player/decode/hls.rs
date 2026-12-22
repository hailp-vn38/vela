use std::{
    io::{self, Read},
    time::Duration,
};

use symphonia::{
    core::{
        audio::{Channels, SampleBuffer},
        codecs::{CODEC_TYPE_AAC, CodecParameters, Decoder as _, DecoderOptions},
        formats::Packet,
        units::TimeBase,
    },
    default::codecs::AacDecoder as SymphoniaAacDecoder,
};

use super::super::buffer::Reader;
use super::Decode;

const AAC_FRAME_SAMPLES: u64 = 1_024;

pub(super) struct HlsDecoder {
    reader: AdtsReader,
    decoder: SymphoniaAacDecoder,
    first_frame: Option<AdtsFrame>,
    rate: u32,
    channels: usize,
    seek_frame: u64,
    output: Vec<f32>,
}

impl HlsDecoder {
    pub(super) fn new(reader: Reader, starts: &[Duration]) -> io::Result<Self> {
        if starts.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "missing HLS segments",
            ));
        }
        let mut reader = AdtsReader::new(reader, starts.to_vec());
        let first = reader
            .next_frame()?
            .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "empty HLS stream"))?;
        let channels = match first.channels {
            1 => Channels::FRONT_LEFT,
            2 => Channels::FRONT_LEFT | Channels::FRONT_RIGHT,
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "HLS AAC supports mono or stereo playback",
                ));
            }
        };
        let mut params = CodecParameters::new();
        let rate = first.rate;
        let channel_count = usize::from(first.channels);
        params
            .for_codec(CODEC_TYPE_AAC)
            .with_sample_rate(rate)
            .with_channels(channels)
            .with_time_base(TimeBase::new(1, rate));
        let decoder = SymphoniaAacDecoder::try_new(&params, &DecoderOptions::default())
            .map_err(|error| io::Error::other(error.to_string()))?;

        Ok(Self {
            reader,
            decoder,
            first_frame: Some(first),
            rate,
            channels: channel_count,
            seek_frame: 0,
            output: Vec::new(),
        })
    }

    fn decode_frame(&mut self) -> Option<Vec<f32>> {
        loop {
            let frame = match self.first_frame.take() {
                Some(frame) => frame,
                None => match self.reader.next_frame() {
                    Ok(frame) => frame?,
                    Err(error) => {
                        eprintln!("music: dừng đọc HLS giữa chừng: {error}");
                        return None;
                    }
                },
            };
            if frame.rate != self.rate || usize::from(frame.channels) != self.channels {
                return None;
            }
            let packet = Packet::new_from_boxed_slice(
                0,
                frame.start_frame,
                AAC_FRAME_SAMPLES,
                frame.data.into_boxed_slice(),
            );
            let decoded = match self.decoder.decode(&packet) {
                Ok(decoded) => decoded,
                Err(error) => {
                    eprintln!("music: bỏ frame HLS AAC lỗi: {error}");
                    continue;
                }
            };
            let spec = *decoded.spec();
            let mut samples = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
            samples.copy_interleaved_ref(decoded);
            let frames = samples.len() / self.channels;
            let from = self
                .seek_frame
                .saturating_sub(frame.start_frame)
                .min(frames as u64) as usize;
            if from == frames {
                continue;
            }
            return Some(samples.samples()[from * self.channels..].to_vec());
        }
    }
}

impl Decode for HlsDecoder {
    fn next(&mut self) -> Option<&[f32]> {
        self.output = self.decode_frame()?;
        Some(&self.output)
    }

    fn seek(&mut self, to: Duration) -> io::Result<()> {
        let segment = self.reader.segment_for(to);
        let start =
            (self.reader.starts[segment].as_secs_f64() * f64::from(self.rate)).round() as u64;
        self.reader.reader.seek_segment(segment)?;
        self.reader.reset(segment);
        self.decoder.reset();
        self.first_frame = None;
        self.seek_frame = (to.as_secs_f64() * f64::from(self.rate)).round() as u64;
        if self.seek_frame < start {
            self.seek_frame = start;
        }
        self.output.clear();
        Ok(())
    }

    fn rate(&self) -> u32 {
        self.rate
    }

    fn channels(&self) -> u16 {
        self.channels as u16
    }
}

struct AdtsReader {
    reader: Reader,
    starts: Vec<Duration>,
    segment: usize,
    local_frames: u64,
    saw_tag: bool,
}

struct AdtsFrame {
    data: Vec<u8>,
    rate: u32,
    channels: u8,
    start_frame: u64,
}

impl AdtsReader {
    fn new(reader: Reader, starts: Vec<Duration>) -> Self {
        Self {
            reader,
            starts,
            segment: 0,
            local_frames: 0,
            saw_tag: false,
        }
    }

    fn segment_for(&self, to: Duration) -> usize {
        self.starts
            .partition_point(|start| *start <= to)
            .saturating_sub(1)
    }

    fn reset(&mut self, segment: usize) {
        self.segment = segment;
        self.local_frames = 0;
        self.saw_tag = false;
    }

    fn next_frame(&mut self) -> io::Result<Option<AdtsFrame>> {
        loop {
            let mut header = [0; 7];
            let count = read_prefix(&mut self.reader, &mut header[..3])?;
            if count == 0 {
                return Ok(None);
            }
            if count != 3 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "short ADTS header",
                ));
            }
            if &header[..3] == b"ID3" {
                let mut tag_header = [0; 7];
                self.reader.read_exact(&mut tag_header)?;
                self.skip_id3(&tag_header)?;
                continue;
            }
            self.reader.read_exact(&mut header[3..])?;
            if header[0] != 0xff || header[1] & 0xf6 != 0xf0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid ADTS sync word",
                ));
            }
            let rate_index = usize::from(header[2] >> 2 & 0x0f);
            let rate = *[
                96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000,
                11_025, 8_000, 7_350,
            ]
            .get(rate_index)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "invalid ADTS sample rate")
            })?;
            let channel_config = (u16::from(header[2] & 1) << 2) | u16::from(header[3] >> 6);
            let channels = match channel_config {
                1 => 1,
                2 => 2,
                _ => {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        "unsupported ADTS channel layout",
                    ));
                }
            };
            let frame_length = (usize::from(header[3] & 3) << 11)
                | (usize::from(header[4]) << 3)
                | usize::from(header[5] >> 5);
            let header_length = if header[1] & 1 == 1 { 7 } else { 9 };
            if frame_length < header_length || (header[6] & 3) != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid ADTS frame length",
                ));
            }
            if header_length == 9 {
                let mut crc = [0; 2];
                self.reader.read_exact(&mut crc)?;
            }
            let mut data = vec![0; frame_length - header_length];
            self.reader.read_exact(&mut data)?;
            let segment_start =
                (self.starts[self.segment].as_secs_f64() * f64::from(rate)).round() as u64;
            let start_frame = segment_start.saturating_add(self.local_frames);
            self.local_frames += AAC_FRAME_SAMPLES;
            return Ok(Some(AdtsFrame {
                data,
                rate,
                channels,
                start_frame,
            }));
        }
    }

    fn skip_id3(&mut self, header: &[u8; 7]) -> io::Result<()> {
        let size = header[3..7]
            .iter()
            .fold(0usize, |size, byte| (size << 7) | usize::from(byte & 0x7f));
        let footer = if header[2] & 0x10 != 0 { 10 } else { 0 };
        let mut remaining = size + footer;
        let mut scratch = [0; 256];
        while remaining > 0 {
            let count = remaining.min(scratch.len());
            self.reader.read_exact(&mut scratch[..count])?;
            remaining -= count;
        }
        if self.saw_tag {
            self.segment = (self.segment + 1).min(self.starts.len() - 1);
        } else {
            self.saw_tag = true;
        }
        self.local_frames = 0;
        Ok(())
    }
}

fn read_prefix(reader: &mut impl Read, output: &mut [u8]) -> io::Result<usize> {
    let mut read = 0;
    while read < output.len() {
        match reader.read(&mut output[read..])? {
            0 => break,
            count => read += count,
        }
    }
    Ok(read)
}

use std::io::{self, Seek, SeekFrom};
use std::time::Duration;

use symphonia::{
    core::{
        audio::SampleBuffer,
        codecs::{CODEC_TYPE_AAC, Decoder as _, DecoderOptions},
        formats::{FormatOptions, FormatReader, SeekMode, SeekTo},
        io::MediaSourceStream,
    },
    default::{codecs::AacDecoder as SymphoniaAacDecoder, formats::IsoMp4Reader},
};

use super::super::buffer::Reader;
use super::Decode;

#[path = "aac/edit.rs"]
mod edit;
use edit::{mp4_edit, scale};

pub(super) struct AacDecoder {
    format: IsoMp4Reader,
    decoder: SymphoniaAacDecoder,
    track_id: u32,
    rate: u32,
    channels: usize,
    edit_start_frame: u64,
    seek_frame: u64,
    end_frame: u64,
    output: Vec<f32>,
}

impl AacDecoder {
    pub(super) fn new(mut reader: Reader) -> io::Result<Self> {
        let edit = mp4_edit(&mut reader)?;
        reader.seek(SeekFrom::Start(0))?;
        let source = MediaSourceStream::new(Box::new(reader), Default::default());
        let format = IsoMp4Reader::try_new(source, &FormatOptions::default())
            .map_err(|error| io::Error::other(error.to_string()))?;
        let track = format
            .tracks()
            .iter()
            .find(|track| track.codec_params.codec == CODEC_TYPE_AAC)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "no AAC track"))?;
        let track_id = track.id;
        let params = track.codec_params.clone();
        let rate = params
            .sample_rate
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing AAC sample rate"))?;
        let channels = params
            .channels
            .map(|channels| channels.count())
            .or_else(|| params.extra_data.as_deref().and_then(aac_channel_count))
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing AAC channels"))?;
        let edit_start_frame = edit
            .filter(|edit| edit.media_time >= 0)
            .map(|edit| scale(edit.media_time as u64, rate, edit.track_scale))
            .unwrap_or_default();
        let duration_frames = edit.and_then(|edit| {
            (edit.duration > 0).then(|| scale(edit.duration, rate, edit.movie_scale))
        });
        let end_frame = duration_frames
            .map(|duration| edit_start_frame.saturating_add(duration))
            .unwrap_or(u64::MAX);
        let decoder = SymphoniaAacDecoder::try_new(&params, &DecoderOptions::default())
            .map_err(|error| io::Error::other(error.to_string()))?;

        Ok(Self {
            format,
            decoder,
            track_id,
            rate,
            channels,
            edit_start_frame,
            seek_frame: edit_start_frame,
            end_frame,
            output: Vec::new(),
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
            let start = packet.ts();
            let decoded = match self.decoder.decode(&packet) {
                Ok(decoded) => decoded,
                Err(error) => {
                    eprintln!("music: bỏ frame AAC lỗi: {error}");
                    continue;
                }
            };
            let spec = *decoded.spec();
            let mut samples = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
            samples.copy_interleaved_ref(decoded);
            let frames = samples.len() / self.channels;
            let from = self.seek_frame.saturating_sub(start).min(frames as u64) as usize;
            let to = self.end_frame.saturating_sub(start).min(frames as u64) as usize;
            if from >= to {
                continue;
            }
            let values = samples.samples();
            return Some(values[from * self.channels..to * self.channels].to_vec());
        }
    }
}

impl Decode for AacDecoder {
    fn next(&mut self) -> Option<&[f32]> {
        self.output = self.decode_packet()?;
        Some(&self.output)
    }

    fn seek(&mut self, to: Duration) -> io::Result<()> {
        let target = self
            .edit_start_frame
            .saturating_add((to.as_secs_f64() * f64::from(self.rate)).round() as u64);
        let time = symphonia::core::units::Time::new(
            target / u64::from(self.rate),
            (target % u64::from(self.rate)) as f64 / f64::from(self.rate),
        );
        self.format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time,
                    track_id: Some(self.track_id),
                },
            )
            .map_err(|error| io::Error::other(error.to_string()))?;
        self.decoder.reset();
        self.seek_frame = target;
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

fn aac_channel_count(config: &[u8]) -> Option<usize> {
    let configuration = usize::from(*config.get(1)? >> 3 & 0x0f);
    match configuration {
        1..=6 => Some(configuration),
        7 => Some(8),
        _ => None,
    }
}

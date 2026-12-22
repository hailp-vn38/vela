//! 24 kHz mono PCM to the bytes of one audio format. No I/O.

use crate::services::inference_api::speech::SAMPLE_RATE_HZ;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpeechFormat {
    Wav,
    Pcm,
}

impl SpeechFormat {
    pub(crate) fn content_type(self) -> &'static str {
        match self {
            Self::Wav => "audio/wav",
            Self::Pcm => "audio/pcm",
        }
    }

    /// Bytes before the first sample.
    pub(crate) fn header(self) -> Vec<u8> {
        match self {
            Self::Wav => wav_header(),
            Self::Pcm => Vec::new(),
        }
    }

    /// Both formats carry 16-bit little-endian samples.
    pub(crate) fn encode(self, pcm: &[i16]) -> Vec<u8> {
        pcm.iter().flat_map(|sample| sample.to_le_bytes()).collect()
    }
}

/// The length is not known when the header is sent, so both sizes are `0xFFFFFFFF`, which players
/// read as "until the end".
fn wav_header() -> Vec<u8> {
    let mut header = Vec::with_capacity(44);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&u32::MAX.to_le_bytes());
    header.extend_from_slice(b"WAVEfmt ");
    header.extend_from_slice(&16_u32.to_le_bytes());
    header.extend_from_slice(&1_u16.to_le_bytes()); // PCM
    header.extend_from_slice(&1_u16.to_le_bytes()); // mono
    header.extend_from_slice(&SAMPLE_RATE_HZ.to_le_bytes());
    header.extend_from_slice(&(SAMPLE_RATE_HZ * 2).to_le_bytes());
    header.extend_from_slice(&2_u16.to_le_bytes());
    header.extend_from_slice(&16_u16.to_le_bytes());
    header.extend_from_slice(b"data");
    header.extend_from_slice(&u32::MAX.to_le_bytes());
    header
}

use crate::innertube::resolve::Codec;
use std::{io, time::Duration};

mod aac;
mod hls;
mod opus;

pub(super) trait Decode: Send {
    fn next(&mut self) -> Option<&[f32]>;
    fn seek(&mut self, to: Duration) -> io::Result<()>;
    fn rate(&self) -> u32;
    fn channels(&self) -> u16;
}

pub(super) fn open(
    reader: super::buffer::Reader,
    codec: Codec,
    segments: &[Duration],
) -> io::Result<Box<dyn Decode>> {
    match (codec, segments.is_empty()) {
        (Codec::Opus, true) => Ok(Box::new(opus::OpusDecoder::new(reader)?)),
        (Codec::Aac, true) => Ok(Box::new(aac::AacDecoder::new(reader)?)),
        (Codec::Aac, false) => Ok(Box::new(hls::HlsDecoder::new(reader, segments)?)),
        _ => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "decoder not implemented",
        )),
    }
}

/// Hết packet: EOF là hết bài bình thường; lỗi khác (mạng, dữ liệu hỏng)
/// cắt bài sớm nên được ghi lại.
fn log_end(error: &symphonia::core::errors::Error) {
    use symphonia::core::errors::Error;
    if !matches!(error, Error::IoError(io) if io.kind() == io::ErrorKind::UnexpectedEof) {
        eprintln!("music: dừng decode giữa chừng: {error}");
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

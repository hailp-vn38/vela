//! Article photos cropped for a Device screen.

use std::io::Cursor;

use image::{ImageReader, Limits, imageops::FilterType};

use crate::NewsError;

pub const PHOTO_WIDTH: u32 = 720;
pub const PHOTO_HEIGHT: u32 = 316;
/// Narrower photos look blurred when stretched over the screen.
const SOURCE_MIN_WIDTH: u32 = 480;
const SOURCE_MAX_SIDE: u32 = 8_000;
const DECODE_MAX_BYTES: u64 = 200 * 1024 * 1024;

/// Decodes and crops a photo to rows of blue, green, red bytes. `None` when it is too narrow.
pub(crate) fn crop(bytes: Vec<u8>) -> Result<Option<Vec<u8>>, NewsError> {
    let invalid = |_| NewsError::Feed("image could not be decoded".into());
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| NewsError::Feed("image could not be read".into()))?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(SOURCE_MAX_SIDE);
    limits.max_image_height = Some(SOURCE_MAX_SIDE);
    limits.max_alloc = Some(DECODE_MAX_BYTES);
    reader.limits(limits);
    let source = reader.decode().map_err(invalid)?;
    let (width, height) = (source.width(), source.height());
    if width < SOURCE_MIN_WIDTH {
        return Ok(None);
    }
    // The largest area with the screen's shape; one fifth of the excess is cut above, so heads stay.
    let crop_width = width.min((height * PHOTO_WIDTH / PHOTO_HEIGHT).max(1));
    let crop_height = height.min((width * PHOTO_HEIGHT / PHOTO_WIDTH).max(1));
    let photo = source
        .crop_imm(
            (width - crop_width) / 2,
            (height - crop_height) / 5,
            crop_width,
            crop_height,
        )
        .resize_exact(PHOTO_WIDTH, PHOTO_HEIGHT, FilterType::Triangle);
    let mut pixels = photo.into_rgb8().into_raw();
    for pixel in pixels.as_chunks_mut::<3>().0 {
        pixel.swap(0, 2);
    }
    Ok(Some(pixels))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, ImageFormat, Rgb, RgbImage};

    fn png(width: u32, height: u32, color: impl Fn(u32) -> [u8; 3]) -> Vec<u8> {
        let photo = RgbImage::from_fn(width, height, |_, y| Rgb(color(y)));
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::from(photo)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    #[test]
    fn photo_fills_the_screen_in_blue_green_red_order() {
        let pixels = crop(png(1_440, 900, |_| [10, 20, 30])).unwrap().unwrap();
        assert_eq!(pixels.len(), (PHOTO_WIDTH * PHOTO_HEIGHT * 3) as usize);
        assert_eq!(pixels[..3], [30, 20, 10]);
    }

    #[test]
    fn a_tall_photo_keeps_more_of_its_top() {
        // 720 × 816 leaves 500 rows to cut: 100 above, 400 below.
        let pixels = crop(png(720, 816, |y| [u8::from(y >= 100) * 200, 0, 0]))
            .unwrap()
            .unwrap();
        assert_eq!(pixels[2], 200);
        let pixels = crop(png(720, 816, |y| [u8::from(y >= 101) * 200, 0, 0]))
            .unwrap()
            .unwrap();
        assert_eq!(pixels[2], 0);
    }

    #[test]
    fn narrow_and_broken_photos_are_told_apart() {
        assert_eq!(crop(png(240, 135, |_| [0; 3])).unwrap(), None);
        assert!(crop(b"not an image".to_vec()).is_err());
    }
}

use reqwest::Client;
use zune_jpeg::{
    JpegDecoder,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

/// Ảnh JPEG của một bìa 292 px chỉ khoảng 30 KB.
const MAX_BYTES: usize = 2 << 20;
const MAX_SIDE: usize = 2048;

/// Tải ảnh bìa, cắt vuông ở giữa rồi co về `side`×`side` điểm XRGB8888 (byte: B, G, R, 0xff).
pub async fn fetch_cover(http: &Client, url: &str, side: usize) -> Option<Vec<u8>> {
    // Máy chủ ảnh tự co theo đuôi URL; `rj`: luôn trả JPEG.
    let url = match url.strip_suffix("=w544-h544") {
        Some(base) => format!("{base}=w{side}-h{side}-l90-rj"),
        None => url.to_owned(),
    };
    fetch_square(http, &url, side).await
}

/// Như [`fetch_cover`], cho địa chỉ ảnh JPEG bất kỳ.
pub async fn fetch_square(http: &Client, url: &str, side: usize) -> Option<Vec<u8>> {
    let mut response = http.get(url).send().await.ok()?.error_for_status().ok()?;
    let mut jpeg = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        jpeg.extend_from_slice(&chunk);
        if jpeg.len() > MAX_BYTES {
            return None;
        }
    }
    decode(&jpeg, side)
}

/// Màu nền hợp với ảnh, 0xRRGGBB: màu nổi bật của ảnh, tối vừa đủ để chữ sáng đọc được.
pub fn cover_color(pixels: &[u8]) -> u32 {
    const LUMA: f32 = 75.0;
    let mut sum = [0f32; 3];
    let mut total = 0f32;
    for pixel in pixels.as_chunks::<4>().0.iter().step_by(7) {
        let [b, g, r] = [pixel[0], pixel[1], pixel[2]].map(f32::from);
        let (high, low) = (r.max(g).max(b), r.min(g).min(b));
        let weight = (high - low).powi(2) + 1.0; // điểm xám gần như không tính
        for (total, value) in sum.iter_mut().zip([r, g, b]) {
            *total += value * weight;
        }
        total += weight;
    }
    let [r, g, b] = sum.map(|value| value / total.max(1.0));
    let luma = (0.299 * r + 0.587 * g + 0.114 * b).max(1.0);
    [r, g, b].iter().fold(0, |color, value| {
        color << 8 | (value * LUMA / luma).min(150.0) as u32
    })
}

fn decode(jpeg: &[u8], side: usize) -> Option<Vec<u8>> {
    let options = DecoderOptions::default()
        .set_max_width(MAX_SIDE)
        .set_max_height(MAX_SIDE)
        .jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(jpeg), options);
    let rgb = decoder.decode().ok()?;
    let (width, height) = decoder.dimensions()?;
    let crop = width.min(height);
    if crop == 0 || rgb.len() < width * height * 3 {
        return None;
    }
    let (left, top) = ((width - crop) / 2, (height - crop) / 2);
    let mut out = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            let (x0, x1, fx) = sample(x, side, crop);
            let (y0, y1, fy) = sample(y, side, crop);
            let at = |x: usize, y: usize, c: usize| {
                f32::from(rgb[((top + y) * width + left + x) * 3 + c])
            };
            for c in [2, 1, 0] {
                let upper = at(x0, y0, c) * (1.0 - fx) + at(x1, y0, c) * fx;
                let lower = at(x0, y1, c) * (1.0 - fx) + at(x1, y1, c) * fx;
                out.push((upper * (1.0 - fy) + lower * fy + 0.5) as u8);
            }
            out.push(0xff);
        }
    }
    Some(out)
}

/// Hai điểm nguồn kề nhau và tỉ lệ trộn cho điểm đích thứ `index`.
fn sample(index: usize, side: usize, crop: usize) -> (usize, usize, f32) {
    let at = ((index as f32 + 0.5) * crop as f32 / side as f32 - 0.5).max(0.0);
    let first = (at as usize).min(crop - 1);
    (first, (first + 1).min(crop - 1), at - first as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 32×16: 8 cột trái xanh dương, 16 cột giữa đỏ, 8 cột phải xanh dương.
    const JPEG: &[u8] = include_bytes!("../tests/fixtures/cover.jpg");

    #[test]
    fn crops_the_centre_and_scales_to_bgrx() {
        let pixels = decode(JPEG, 10).unwrap();
        assert_eq!(pixels.len(), 10 * 10 * 4);
        for pixel in pixels.chunks(4) {
            assert!(
                pixel[0] < 40 && pixel[1] < 40 && pixel[2] > 215,
                "{pixel:?}"
            );
            assert_eq!(pixel[3], 0xff);
        }
    }

    #[test]
    fn colour_follows_the_vivid_part_and_stays_dark() {
        let mut pixels = [230u8, 230, 230, 255].repeat(700);
        pixels.extend([20u8, 40, 220, 255].repeat(300)); // đỏ
        let color = cover_color(&pixels);
        let [r, g, b] = [color >> 16, color >> 8 & 255, color & 255];
        assert!(r > 2 * g && r > 2 * b, "{color:06x}");
        assert!((299 * r + 587 * g + 114 * b) / 1000 <= 75, "{color:06x}");
    }

    #[test]
    fn rejects_what_is_not_a_jpeg() {
        assert!(decode(b"<html>", 10).is_none());
        assert!(decode(&JPEG[..20], 10).is_none());
    }
}

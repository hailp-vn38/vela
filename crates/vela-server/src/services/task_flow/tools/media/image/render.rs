//! Standalone SVG card and PNG gradient renderers (no external imaging crates).

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

pub(crate) fn extract_svg_root_dimensions(raw_svg: &str) -> Option<(u32, u32)> {
    let trimmed = raw_svg.trim();
    if !trimmed.get(..4)?.eq_ignore_ascii_case("<svg") {
        return None;
    }
    let tag_end = trimmed.find('>')?;
    let open_tag = &trimmed[4..tag_end];
    let parse_dim = |s: &str| -> Option<u32> {
        let digits: String = s
            .trim()
            .trim_end_matches("px")
            .trim()
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        digits
            .parse::<f64>()
            .ok()
            .filter(|&v| v >= 16.0)
            .map(|v| (v.round() as u32).clamp(16, 2048))
    };
    let attr_w = crate::services::task_flow::tools::web::get_attr(open_tag, "width")
        .and_then(|v| parse_dim(&v));
    let attr_h = crate::services::task_flow::tools::web::get_attr(open_tag, "height")
        .and_then(|v| parse_dim(&v));
    if let (Some(w), Some(h)) = (attr_w, attr_h) {
        return Some((w, h));
    }
    if let Some(vb) = crate::services::task_flow::tools::web::get_attr(open_tag, "viewbox") {
        let nums: Vec<f64> = vb
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f64>().ok())
            .collect();
        if nums.len() == 4 && nums[2] >= 16.0 && nums[3] >= 16.0 {
            let w = attr_w.unwrap_or_else(|| (nums[2].round() as u32).clamp(16, 2048));
            let h = attr_h.unwrap_or_else(|| (nums[3].round() as u32).clamp(16, 2048));
            return Some((w, h));
        }
    }
    None
}

pub(crate) fn ensure_svg_root_dimensions(
    raw_svg: &str,
    width: u32,
    height: u32,
) -> (String, u32, u32) {
    if let Some((svg_w, svg_h)) = extract_svg_root_dimensions(raw_svg) {
        return (raw_svg.to_string(), svg_w, svg_h);
    }
    let trimmed = raw_svg.trim();
    if trimmed.len() >= 4 && trimmed[..4].eq_ignore_ascii_case("<svg") {
        let injected = format!(
            r#"<svg width="{width}" height="{height}" viewBox="0 0 {width} {height}"{}"#,
            &trimmed[4..]
        );
        return (injected, width, height);
    }
    (trimmed.to_string(), width, height)
}

fn wrap_prompt_lines(prompt: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for para in prompt.lines().map(str::trim).filter(|s| !s.is_empty()) {
        let mut current = String::new();
        for word in para.split_whitespace() {
            if !current.is_empty() && current.chars().count() + 1 + word.chars().count() > max_chars
            {
                lines.push(xml_escape(&current));
                current.clear();
                if lines.len() >= max_lines {
                    return lines;
                }
            }
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        }
        if !current.is_empty() && lines.len() < max_lines {
            lines.push(xml_escape(&current));
        }
        if lines.len() >= max_lines {
            break;
        }
    }
    lines
}

pub(crate) fn render_svg_card(
    width: u32,
    height: u32,
    title: &str,
    prompt: &str,
    custom_body: Option<&str>,
) -> String {
    let safe_title = xml_escape(title);
    let body_markup = match custom_body {
        Some(custom) if !custom.trim().is_empty() => {
            let safe_prompt = xml_escape(&prompt.chars().take(160).collect::<String>());
            format!(
                r##"  <text x="32" y="92" fill="#94a3b8" font-family="sans-serif" font-size="14">{safe_prompt}</text>
  {custom}"##
            )
        }
        _ => {
            let max_chars = ((width.saturating_sub(96)) / 9).clamp(32, 110) as usize;
            let lines = wrap_prompt_lines(prompt, max_chars, 10);
            let box_w = width.saturating_sub(64).max(64);
            let box_h = height.saturating_sub(116).max(64);
            let tspans: String = lines
                .iter()
                .enumerate()
                .map(|(i, line)| {
                    format!(
                        "    <tspan x=\"52\" y=\"{}\">{line}</tspan>\n",
                        132 + (i as u32) * 24
                    )
                })
                .collect();
            format!(
                r##"  <rect x="32" y="88" width="{box_w}" height="{box_h}" rx="12" fill="#1e293b" stroke="#334155" stroke-width="1.5"/>
  <text fill="#e2e8f0" font-family="sans-serif" font-size="15">
{tspans}  </text>"##
            )
        }
    };
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">
  <defs>
    <linearGradient id="bg" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="#0f172a"/>
      <stop offset="100%" stop-color="#1e293b"/>
    </linearGradient>
  </defs>
  <rect width="100%" height="100%" rx="16" fill="url(#bg)"/>
  <text x="32" y="56" fill="#f8fafc" font-family="sans-serif" font-size="24" font-weight="bold">{safe_title}</text>
{body_markup}
</svg>
"##
    )
}

/// Kết xuất một ảnh PNG chuẩn (8-bit RGB, uncompressed zlib blocks + Adler32 + CRC32) không cần thư viện ngoài.
pub(crate) fn encode_gradient_png(width: u32, height: u32, seed_text: &str) -> Vec<u8> {
    let mut seed: u32 = 0x811c_9dc5;
    for b in seed_text.bytes() {
        seed ^= u32::from(b);
        seed = seed.wrapping_mul(0x0100_0193);
    }
    let r_base = (seed & 0xff) as u8;
    let g_base = ((seed >> 8) & 0xff) as u8;
    let b_base = ((seed >> 16) & 0xff) as u8;

    // Mỗi dòng scanline gồm 1 filter byte (0) + width * 3 bytes RGB
    let row_len = 1 + (width as usize) * 3;
    let mut raw_scanlines = Vec::with_capacity(row_len * (height as usize));
    for y in 0..height {
        raw_scanlines.push(0u8); // Filter type 0 (None)
        for x in 0..width {
            let r = r_base.wrapping_add(((x * 255) / width.max(1)) as u8);
            let g = g_base.wrapping_add(((y * 255) / height.max(1)) as u8);
            let b = b_base;
            raw_scanlines.extend_from_slice(&[r, g, b]);
        }
    }

    let zlib_stream = wrap_zlib_stored(&raw_scanlines);

    let mut png = Vec::with_capacity(64 + zlib_stream.len());
    // PNG signature
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    // IHDR chunk (width, height, bit_depth=8, color_type=2 RGB, compression=0, filter=0, interlace=0)
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    write_png_chunk(&mut png, b"IHDR", &ihdr);

    // IDAT chunk
    write_png_chunk(&mut png, b"IDAT", &zlib_stream);

    // IEND chunk
    write_png_chunk(&mut png, b"IEND", &[]);
    png
}

fn wrap_zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + (data.len() / 65535 + 1) * 5 + 6);
    // Zlib header: CMF=0x78 (deflate, 32K window), FLG=0x01 (no dict, check bits)
    out.extend_from_slice(&[0x78, 0x01]);

    let chunks: Vec<&[u8]> = if data.is_empty() {
        vec![&[]]
    } else {
        data.chunks(65_535).collect()
    };
    for (i, chunk) in chunks.iter().enumerate() {
        let is_last = i + 1 == chunks.len();
        out.push(if is_last { 0x01 } else { 0x00 });
        let len = chunk.len() as u16;
        let nlen = !len;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&nlen.to_le_bytes());
        out.extend_from_slice(chunk);
    }

    let adler = adler32(data);
    out.extend_from_slice(&adler.to_be_bytes());
    out
}

fn adler32(data: &[u8]) -> u32 {
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

fn crc32(chunk_type: &[u8; 4], chunk_data: &[u8]) -> u32 {
    let mut crc: u32 = 0xffff_ffff;
    for &byte in chunk_type.iter().chain(chunk_data.iter()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xedb8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn write_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], chunk_data: &[u8]) {
    let len = chunk_data.len() as u32;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(chunk_data);
    let crc = crc32(chunk_type, chunk_data);
    out.extend_from_slice(&crc.to_be_bytes());
}

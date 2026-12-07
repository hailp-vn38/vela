//! Built-in image renderer used when no image provider is configured (or for SVG):
//! standalone PNG (IHDR/IDAT + CRC32) and SVG output from the prompt / `svg_content`.

use super::render::{encode_gradient_png, ensure_svg_root_dimensions, render_svg_card};
use crate::services::task_flow::tools::media::types::{
    GeneratedImagePayload, ImageGenerationRequest,
};

pub(crate) fn default_generate(req: &ImageGenerationRequest) -> GeneratedImagePayload {
    let (width, height) = req.effective_dimensions();

    if req.is_svg() {
        let (svg, final_w, final_h) = match req.svg_content {
            Some(ref raw)
                if raw
                    .trim()
                    .get(..4)
                    .is_some_and(|p| p.eq_ignore_ascii_case("<svg")) =>
            {
                ensure_svg_root_dimensions(raw.trim(), width, height)
            }
            Some(ref inner) => (
                render_svg_card(
                    width,
                    height,
                    req.title.as_deref().unwrap_or("Generated Diagram"),
                    &req.prompt,
                    Some(inner),
                ),
                width,
                height,
            ),
            None => (
                render_svg_card(
                    width,
                    height,
                    req.title.as_deref().unwrap_or("Visual Summary"),
                    &req.prompt,
                    None,
                ),
                width,
                height,
            ),
        };
        let stem = wiki::slugify(
            req.filename
                .trim_end_matches(".svg")
                .trim_end_matches(".png"),
            64,
        );
        let safe_name = format!("{}.svg", if stem.is_empty() { "image" } else { &stem });
        return GeneratedImagePayload {
            filename: safe_name,
            mime_type: "image/svg+xml".to_string(),
            bytes: svg.into_bytes(),
            width: final_w,
            height: final_h,
            provider: "builtin_svg_renderer".to_string(),
        };
    }

    let png_bytes = encode_gradient_png(width, height, &req.prompt);
    let stem = wiki::slugify(
        req.filename
            .trim_end_matches(".png")
            .trim_end_matches(".svg"),
        64,
    );
    let safe_name = format!("{}.png", if stem.is_empty() { "image" } else { &stem });
    GeneratedImagePayload {
        filename: safe_name,
        mime_type: "image/png".to_string(),
        bytes: png_bytes,
        width,
        height,
        provider: "builtin_png_renderer".to_string(),
    }
}

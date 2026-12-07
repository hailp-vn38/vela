use orchestrator::{CancelSignal, test_support::ScriptedGateway};
use serde_json::json;

use super::{backend, media_tools, result_of, run_script};
use crate::services::task_flow::tools::media::types::ImageGenerationRequest;
use crate::services::task_flow::tools::media::{
    DEFAULT_PNG_HEIGHT, DEFAULT_PNG_WIDTH, DEFAULT_SVG_HEIGHT, DEFAULT_SVG_WIDTH,
};

fn request(format: &str, width: u32, height: u32, svg: Option<&str>) -> ImageGenerationRequest {
    ImageGenerationRequest {
        prompt: "Step 1: Collect -> Step 2: Analyze".into(),
        title: Some("Pipeline Flow".into()),
        filename: format!("out.{format}"),
        format: format.into(),
        width,
        height,
        svg_content: svg.map(str::to_owned),
        reference_images: Vec::new(),
        transparent_background: false,
    }
}

fn png_dims(bytes: &[u8]) -> (u32, u32) {
    (
        u32::from_be_bytes(bytes[16..20].try_into().unwrap()),
        u32::from_be_bytes(bytes[20..24].try_into().unwrap()),
    )
}

#[tokio::test]
async fn builtin_image_backend_honours_default_and_custom_dimensions() {
    let cancel = CancelSignal::default();
    let backend = backend();

    let png = backend
        .generate_image(&request("png", 0, 0, None), &cancel)
        .await
        .unwrap();
    assert_eq!(
        (png.width, png.height),
        (DEFAULT_PNG_WIDTH, DEFAULT_PNG_HEIGHT)
    );
    assert_eq!(png.mime_type, "image/png");
    assert_eq!(png_dims(&png.bytes), (1024, 1024));

    let wide = backend
        .generate_image(&request("png", 1792, 1024, None), &cancel)
        .await
        .unwrap();
    assert_eq!(png_dims(&wide.bytes), (1792, 1024));

    let svg = backend
        .generate_image(&request("svg", 0, 0, None), &cancel)
        .await
        .unwrap();
    assert_eq!(
        (svg.width, svg.height),
        (DEFAULT_SVG_WIDTH, DEFAULT_SVG_HEIGHT)
    );
    assert_eq!(svg.mime_type, "image/svg+xml");
    let text = String::from_utf8(svg.bytes).unwrap();
    assert!(text.contains("width=\"1200\" height=\"675\""));
    assert!(text.contains("<tspan"));

    let custom = backend
        .generate_image(
            &request(
                "svg",
                0,
                0,
                Some(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 960 540" width="960" height="540"><rect/></svg>"#),
            ),
            &cancel,
        )
        .await
        .unwrap();
    assert_eq!((custom.width, custom.height), (960, 540));
}

#[tokio::test]
async fn image_create_publishes_png_and_svg_artifacts() {
    let gw = ScriptedGateway::with_provider("test");
    gw.push_tool_calls(
        "",
        vec![
            (
                "p",
                "image_create",
                json!({"filename": "banner.png", "prompt": "B200 rack", "width": 64, "height": 48}),
            ),
            (
                "s",
                "image_create",
                json!({"filename": "topology.svg", "prompt": "NVLink", "title": "Topology"}),
            ),
        ],
    );
    gw.push_text("done");
    let results = run_script(gw, media_tools()).await;
    let texts: Vec<&str> = results
        .iter()
        .filter(|(n, _)| n == "image_create")
        .map(|(_, t)| t.as_str())
        .collect();
    assert!(texts.iter().any(|t| t.contains("mime=image/png")
        && t.contains("width=64, height=48")
        && t.contains("provider=builtin_png_renderer")));
    assert!(texts.iter().any(|t| t.contains("mime=image/svg+xml")
        && t.contains("width=1200, height=675")
        && t.contains("provider=builtin_svg_renderer")));
}

#[tokio::test]
async fn image_create_enforces_max_reference_images() {
    let gw = ScriptedGateway::with_provider("test");
    let refs: Vec<String> = (0..5).map(|i| format!("art-{i}")).collect();
    gw.push_tool_calls(
        "",
        vec![(
            "r",
            "image_create",
            json!({"filename": "x.png", "prompt": "p", "reference_artifact_ids": refs}),
        )],
    );
    gw.push_text("done");
    let results = run_script(gw, media_tools()).await;
    assert!(result_of(&results, "image_create").contains("TOO_MANY_REFERENCE_IMAGES"));
}

#[tokio::test]
async fn image_create_schema_requires_prompt() {
    let gw = ScriptedGateway::with_provider("test");
    gw.push_tool_calls(
        "",
        vec![("m", "image_create", json!({"filename": "x.png"}))],
    );
    gw.push_tool_calls(
        "",
        vec![(
            "b",
            "image_create",
            json!({"filename": "x.png", "prompt": "  "}),
        )],
    );
    gw.push_text("done");
    let results = run_script(gw, media_tools()).await;
    // Missing `prompt` is rejected by the runtime schema check before the tool runs.
    let missing = results
        .iter()
        .find(|(n, _)| n == "image_create")
        .map(|(_, t)| t.as_str())
        .unwrap();
    assert!(missing.contains("INVALID_ARGUMENTS"), "{missing}");
    // A blank `prompt` passes the schema and is rejected by the tool itself.
    let blank = result_of(&results, "image_create");
    assert!(blank.contains("Missing prompt"), "{blank}");
}

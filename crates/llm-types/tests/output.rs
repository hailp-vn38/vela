use llm_types::{LlmDiagnosticMedia, LlmOutput, MediaPart};

const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";

#[test]
fn diagnostic_media_sniffs_mime_over_declared_type() {
    let output = LlmOutput::single_media(PNG_MAGIC.to_vec(), "application/octet-stream");

    assert_eq!(
        output.diagnostic_media(),
        Some(LlmDiagnosticMedia {
            mime_type: "image/png".to_owned(),
            data_url: "data:image/png;base64,iVBORw0KGgo=".to_owned(),
        })
    );
}

#[test]
fn diagnostic_media_is_none_for_text_embeddings_and_empty_media() {
    assert_eq!(LlmOutput::Text("hi".to_owned()).diagnostic_media(), None);
    assert_eq!(
        LlmOutput::Embeddings {
            vectors: vec![vec![1.0]],
            dimensions: 1,
        }
        .diagnostic_media(),
        None
    );
    assert_eq!(
        LlmOutput::single_media(Vec::new(), "image/png").diagnostic_media(),
        None
    );
}

#[test]
fn diagnostic_summary_describes_each_output_kind() {
    assert_eq!(
        LlmOutput::Text("hello".to_owned()).diagnostic_summary(),
        "hello"
    );
    assert_eq!(
        LlmOutput::single_media(vec![0; 3], "image/png").diagnostic_summary(),
        "Generated image/png (3 bytes)"
    );
    let clips = LlmOutput::from_media_parts(
        vec![
            MediaPart {
                bytes: vec![0; 2],
                mime_type: "video/mp4".to_owned(),
            },
            MediaPart {
                bytes: vec![0; 3],
                mime_type: "video/mp4".to_owned(),
            },
        ],
        None,
    )
    .unwrap();
    assert_eq!(
        clips.diagnostic_summary(),
        "Generated 2 video/mp4 clip(s) (5 bytes total)"
    );
    let embeddings = LlmOutput::Embeddings {
        vectors: vec![vec![0.0; 3], vec![0.0; 3]],
        dimensions: 3,
    };
    assert_eq!(
        embeddings.diagnostic_summary(),
        "Embedded 2 input(s) (dimensions=3)"
    );
}

#[test]
fn media_parts_split_into_first_part_and_extras_and_back() {
    let parts = vec![
        MediaPart {
            bytes: vec![1],
            mime_type: "image/png".to_owned(),
        },
        MediaPart {
            bytes: vec![2],
            mime_type: "image/jpeg".to_owned(),
        },
    ];

    let output = LlmOutput::from_media_parts(parts.clone(), Some("done".to_owned())).unwrap();

    assert_eq!(
        output,
        LlmOutput::Media {
            bytes: vec![1],
            mime_type: "image/png".to_owned(),
            extra_parts: vec![parts[1].clone()],
            assistant_message: Some("done".to_owned()),
        }
    );
    assert_eq!(
        output.into_media_parts(),
        Some((parts, Some("done".to_owned())))
    );
}

#[test]
fn from_media_parts_is_none_when_empty_and_into_media_parts_is_none_for_non_media() {
    assert_eq!(LlmOutput::from_media_parts(Vec::new(), None), None);
    assert_eq!(LlmOutput::Text("x".to_owned()).into_media_parts(), None);
}

use llm_types::{LlmError, ReferenceImage};

const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";

#[test]
fn reference_image_takes_mime_from_magic_bytes() {
    let mut bytes = PNG_MAGIC.to_vec();
    bytes.extend_from_slice(&[0, 0, 0, 0]);

    let image = ReferenceImage::from_bytes(bytes.clone(), "image/jpeg").unwrap();

    assert_eq!(image.mime_type, "image/png");
    assert_eq!(image.bytes, bytes);
}

#[test]
fn reference_image_falls_back_to_declared_image_mime() {
    let image = ReferenceImage::from_bytes(vec![1, 2, 3], "image/webp").unwrap();

    assert_eq!(image.mime_type, "image/webp");
}

#[test]
fn reference_image_rejects_empty_and_non_image_input() {
    assert_eq!(
        ReferenceImage::from_bytes(Vec::new(), "image/png"),
        Err(LlmError::Rejected)
    );
    assert_eq!(
        ReferenceImage::from_bytes(vec![1, 2, 3], "text/plain"),
        Err(LlmError::Rejected)
    );
    // WAVE magic is sniffed as audio, so it is not an image even with an image fallback.
    let wav = b"RIFF\0\0\0\0WAVE".to_vec();
    assert_eq!(
        ReferenceImage::from_bytes(wav, "image/png"),
        Err(LlmError::Rejected)
    );
}

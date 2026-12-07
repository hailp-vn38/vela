/// Tạo một file PDF 1.4 mẫu chứa tài liệu kỹ thuật để chạy thử nghiệm luồng `PDF -> anydoc -> Wiki`.
pub fn build_sample_technical_pdf() -> Vec<u8> {
    let lines: &[(u16, &str)] = &[
        (18, "Hybrid Vector and Lexical Retrieval in Local LLM Wikis"),
        (14, "1. Architecture Overview"),
        (
            11,
            "Modern retrieval systems often suffer from context fragmentation when chunking documents blindly.",
        ),
        (
            11,
            "Combining Andrej Karpathy LLM Wiki architecture with QMD hybrid search solves this problem.",
        ),
        (
            11,
            "Raw documents in sources are converted from PDF to Markdown using Anydoc and indexed locally.",
        ),
        (14, "2. Reciprocal Rank Fusion and SQLite FTS5"),
        (
            11,
            "Lexical search uses SQLite FTS5 with BM25 scoring to capture exact identifiers and symbols.",
        ),
        (
            11,
            "Semantic search uses cosine similarity over dense embeddings stored in chunk vectors.",
        ),
        (
            11,
            "Reciprocal Rank Fusion merges both ranked lists with constant k equal to 60 and a 2x primary weight.",
        ),
        (
            11,
            "Top ranked candidates receive an explicit rank bonus of 0.05 for rank 1 and 0.02 for ranks 2 to 3.",
        ),
        (14, "3. Obsidian Graph View and Bidirectional WikiLinks"),
        (
            11,
            "Each compiled source summary in wiki sources links to canonical Entity and Concept pages.",
        ),
        (
            11,
            "Wiki Lint audits broken links, orphan wiki pages, and uningested sources automatically.",
        ),
    ];

    let mut stream = String::from("BT\n");
    let mut y = 730i32;
    for &(font_size, text) in lines {
        let escaped = text
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)");
        stream.push_str(&format!(
            "/F1 {font_size} Tf\n1 0 0 1 54 {y} Tm\n({escaped}) Tj\n"
        ));
        y -= if font_size >= 14 { 28 } else { 18 };
    }
    stream.push_str("ET\n");

    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>".to_string(),
        format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];

    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (index, body) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", index + 1).as_bytes());
    }
    let xref = pdf.len();
    pdf.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for off in &offsets {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    pdf
}

const THINK_OPEN: &str = "<think>";
const THINK_CLOSE: &str = "</think>";

/// Loại bỏ mọi khối `<think>...</think>` (kể cả khối `<think>` bị cắt cụt cuối chuỗi do chạm
/// `max_output_tokens` hoặc phần suy nghĩ đầu chuỗi chỉ có thẻ đóng `</think>`).
pub fn strip_thinking_blocks(text: &str) -> String {
    if !text.contains(THINK_OPEN) && !text.contains(THINK_CLOSE) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;

    // Trường hợp prompt template của model mở sẵn `<think>` nên phần sinh ra bắt đầu bằng
    // nội dung suy nghĩ rồi đóng `</think>` mà không có thẻ mở `<think>` phía trước.
    if let Some(close_idx) = rest.find(THINK_CLOSE) {
        let open_idx = rest.find(THINK_OPEN);
        if open_idx.is_none_or(|o| close_idx < o) {
            rest = &rest[close_idx + THINK_CLOSE.len()..];
            rest = rest.trim_start();
        }
    }

    while let Some(open_idx) = rest.find(THINK_OPEN) {
        let prefix = &rest[..open_idx];
        if !(out.is_empty() && prefix.trim().is_empty()) {
            out.push_str(prefix);
        }
        let after_open = &rest[open_idx + THINK_OPEN.len()..];
        match after_open.find(THINK_CLOSE) {
            Some(close_idx) => {
                rest = &after_open[close_idx + THINK_CLOSE.len()..];
                if out.is_empty() {
                    rest = rest.trim_start();
                } else if out.ends_with('\n') {
                    rest = rest.trim_start_matches(['\r', '\n']);
                } else if out.ends_with(' ') && rest.starts_with(' ') {
                    rest = rest.trim_start_matches(' ');
                }
            }
            None => {
                // Khối `<think>` chưa đóng (bị cắt bởi max_output_tokens) -> bỏ toàn bộ phần còn lại.
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

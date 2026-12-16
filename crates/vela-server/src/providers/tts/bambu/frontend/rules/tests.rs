use super::{general::format_vietnamese, pre_rules_vi};

#[track_caller]
fn reads(input: &str, expected: &str) {
    assert_eq!(pre_rules_vi(input), expected, "input: {input}");
}

#[test]
fn numbers_money_and_codes_get_their_spoken_form() {
    reads("Giá 1.500k một bộ", "Giá 1.500.000 một bộ");
    reads("Mạnh gấp 3x", "Mạnh gấp 3 lần");
    reads("Hạng #1 thế giới", "Hạng số 1 thế giới");
    reads("Cần 1/2 triệu", "Cần nửa triệu");
    reads("Mất 2/3 tỷ", "Mất 2 phần 3 tỷ");
    reads("Doanh thu Q3/2024 tăng", "Doanh thu quý 3 năm 2024 tăng");
    reads("Vé $15", "Vé 15 đô la");
    reads("Vốn 3,2 tỷ USD", "Vốn 3,2 tỷ đô la");
    reads("Gọi 0912 345 678 nhé", "Gọi 0 9 1 2, 3 4 5, 6 7 8 nhé");
}

#[test]
fn calendar_scores_and_names_follow_the_reference_rules() {
    reads("Họp lúc 17h00", "Họp lúc 17 giờ");
    reads("Đội nhà thắng 3-1", "Đội nhà thắng 3 1");
    reads("Hạn chót đến 15/8", "Hạn chót đến ngày 15/8");
    reads("Chương XIX kết thúc", "Chương 19 kết thúc");
    reads("Card RTX 3060 mới", "Card RTX ba không sáu không mới");
    // A currency is not a product model, and is read as money.
    reads("Tỷ giá USD 2024", "Tỷ giá đô la 2024");
    reads("Đi Plei Ku", "Đi Plây Cu");
}

#[test]
fn only_real_formulas_are_spelled_as_chemistry() {
    reads("Axit H₂SO₄ đặc", "Axit hát 2 ét ô 4 đặc");
    reads("Muối NaCl", "Muối nờ a xê lờ");
    // Plain capitals are abbreviations, not formulas.
    reads("Công ty CP", "Công ty CP");
}

#[test]
fn formulas_read_their_symbols_and_skip_everyday_readings() {
    reads("Giải 3x + 1 = 7", "Giải 3 x + 1 = 7");
    reads("Tính f(x) = √16", "Tính f của x = căn bậc hai của 16");
    reads("Với 3/4 + 1/4", "Với 3 phần 4 + 1 phần 4");
}

#[test]
fn thousands_are_written_with_vietnamese_separators() {
    assert_eq!(format_vietnamese(2_500.0), "2.500");
    assert_eq!(format_vietnamese(1_500_000.0), "1.500.000");
    assert_eq!(format_vietnamese(2.5), "2,5");
}

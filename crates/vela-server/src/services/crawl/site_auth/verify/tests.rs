use super::*;

#[test]
fn not_redirect_to_matches_path_without_matching_other_url_components() {
    let url = Url::parse("https://forum.example.com/news?next=/login").unwrap();
    assert!(!matches_not_redirect_to(&url, "/login"));
    assert!(matches_not_redirect_to(&url, "/news"));
}

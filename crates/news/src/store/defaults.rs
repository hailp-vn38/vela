use rusqlite::{Transaction, params};

pub(super) fn seed(transaction: &Transaction<'_>, now: i64) -> rusqlite::Result<()> {
    for (slug, name) in [
        ("technology", "Công nghệ & Kỹ thuật"),
        ("finance", "Tài chính & Kinh tế"),
        ("world_politics", "Chính trị & Thế giới"),
        ("vietnam", "Thông tin trong nước"),
    ] {
        transaction.execute(
            "INSERT INTO topics (slug, name) VALUES (?1, ?2)",
            params![slug, name],
        )?;
    }

    let sources = [
        (
            "technology",
            "IEEE Spectrum",
            "https://spectrum.ieee.org/feeds/feed.rss",
            "en",
            Some(".body-description"),
            true,
        ),
        (
            "technology",
            "Hackaday",
            "https://hackaday.com/blog/feed/",
            "en",
            Some(".entry-content"),
            true,
        ),
        (
            "technology",
            "CNX Software",
            "https://www.cnx-software.com/feed/",
            "en",
            Some(".entry-content"),
            true,
        ),
        (
            "technology",
            "VnExpress – Khoa học công nghệ",
            "https://vnexpress.net/rss/khoa-hoc-cong-nghe.rss",
            "vi",
            None,
            true,
        ),
        (
            "finance",
            "BBC Business",
            "https://feeds.bbci.co.uk/news/business/rss.xml",
            "en",
            None,
            true,
        ),
        (
            "finance",
            "VnExpress – Kinh doanh",
            "https://vnexpress.net/rss/kinh-doanh.rss",
            "vi",
            None,
            true,
        ),
        (
            "finance",
            "Tuổi Trẻ – Kinh doanh",
            "https://tuoitre.vn/rss/kinh-doanh.rss",
            "vi",
            Some(".detail-content"),
            true,
        ),
        (
            "world_politics",
            "BBC World",
            "https://feeds.bbci.co.uk/news/world/rss.xml",
            "en",
            None,
            true,
        ),
        (
            "world_politics",
            "The Guardian – World",
            "https://www.theguardian.com/world/rss",
            "en",
            None,
            true,
        ),
        (
            "world_politics",
            "Al Jazeera English",
            "https://www.aljazeera.com/xml/rss/all.xml",
            "en",
            None,
            true,
        ),
        (
            "world_politics",
            "VnExpress – Thế giới",
            "https://vnexpress.net/rss/the-gioi.rss",
            "vi",
            None,
            true,
        ),
        (
            "vietnam",
            "VnExpress – Thời sự",
            "https://vnexpress.net/rss/thoi-su.rss",
            "vi",
            None,
            true,
        ),
        (
            "vietnam",
            "Tuổi Trẻ – Thời sự",
            "https://tuoitre.vn/rss/thoi-su.rss",
            "vi",
            Some(".detail-content"),
            true,
        ),
        (
            "vietnam",
            "Công báo Chính phủ – Văn bản mới",
            "https://congbao.chinhphu.vn/cac-van-ban-moi-ban-hanh.rss",
            "vi",
            None,
            false,
        ),
    ];

    for (topic_slug, name, rss_url, language, selector, fetch_detail) in sources {
        transaction.execute(
            "INSERT INTO sources
                (name, rss_url, topic_id, language, enabled, translate, fetch_detail, content_selector, created_at)
             VALUES (?1, ?2, (SELECT id FROM topics WHERE slug = ?3), ?4, 1, 'auto', ?5, ?6, ?7)",
            params![name, rss_url, topic_slug, language, fetch_detail, selector, now],
        )?;
    }

    transaction.execute(
        "INSERT INTO settings (key, value) VALUES
            ('refresh_times', '[\"07:00\",\"19:00\"]'),
            ('timezone', 'Asia/Ho_Chi_Minh'),
            ('target_language', 'vi'),
            ('llm_enabled', 'true')",
        [],
    )?;
    Ok(())
}
